//! One request from start to end: read it, render and fit the prompt, bring the KV in line (text or
//! media prefill), build the answer's constraints, generate, and report what happened.

use super::constraints::{Constraints, Shape};
use super::decode::Gen;
use super::output::{Output, Rules};
use super::prefill::{PrefillInput, Prefilled};
use super::request::Request;
use super::sequence::{set_grammar, Sequence};
use super::template::Renderer;
use super::thinking::ThinkPlan;
use super::StreamOptions;
use crate::ffi::llama_cpp;
use crate::native::context::SafeBatch;
use crate::native::core::{ContextReport, NativeLlama};
use cluaiz_models::types::StructuralDNA;
use std::sync::atomic::Ordering;
use tracing::info;

/// An answer shorter than this does not update the decode speed Auto effort uses (start-up costs
/// dominate a few tokens)
const MIN_TOKENS_FOR_SPEED: i32 = 32;

pub(super) fn run(
    llama: &mut NativeLlama,
    prompt: &str,
    max_tokens: usize,
    dna: &StructuralDNA,
    last_prefilled_tokens: &[i32],
    mut callback: Box<dyn FnMut(String) -> bool + Send + 'static>,
    options: StreamOptions<'_>,
) -> anyhow::Result<Vec<i32>> {
    let StreamOptions { media, skip_reasoning, cancel, seq_id } = options;
    let is_media = media.is_some();
    // A slot is one KV sequence of the context; media prompts are evaluated into the first one only
    if seq_id < 0 || seq_id as u32 >= llama.n_slots {
        anyhow::bail!("slot {seq_id} does not exist: the context holds {} slots", llama.n_slots);
    }
    if is_media && seq_id != crate::native::context::FIRST_SLOT {
        anyhow::bail!("Media requests run in the first slot only");
    }
    if is_media && !last_prefilled_tokens.is_empty() {
        anyhow::bail!("Text-only prefix reuse is unavailable for media requests");
    }
    // SAFETY: exclusively borrowed, initialized model/context; native batch/sampler owners retain their
    // allocations through every decode and release them once.
    unsafe {
        // 🛑 ROOT FIX: Reset interrupt signal when entering generation to ensure pivot works!
        if !is_media {
            llama.interrupt_signal.store(false, Ordering::SeqCst);
        }
        llama.reset_timings(seq_id);
        tracing::debug!("🔥 [NativeStream] stream_tokens CALLED! prompt len={}", prompt.len());
        let request = Request::parse(prompt);
        let is_pivot = request.is_pivot;
        let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
        // A media prompt matches the KV against its own chunk layout during evaluation
        if !is_pivot && !is_media {
            if !last_prefilled_tokens.is_empty() {
                // Keep the loaded KV cache sequence, only remove anything AFTER the loaded tokens
                llama_cpp::llama_memory_seq_rm(mem, seq_id, last_prefilled_tokens.len() as i32, -1);
            } else {
                llama_cpp::llama_memory_seq_rm(mem, seq_id, -1, -1);
            }
        }
        let think = ThinkPlan::decide(llama, dna, &request);
        let mut messages = request.messages.clone();
        if messages.is_empty() {
            // Plain text (CLI / TUI): one user message through the model's own template. No caller sends
            // pre-formatted prompts, so the text is never guessed to be one by its markers.
            messages.push(("user".to_string(), request.text.clone()));
        }
        // Calls a provider's model made earlier in the chat keep what that provider sent with them (a
        // thought signature); this model sees only their names and arguments
        let mut messages = cluaiz_core::tool_calls::without_provider_data(&messages);
        let vocab = llama_cpp::llama_model_get_vocab(llama.model_ptr);
        if llama_cpp::llama_vocab_n_tokens(vocab) <= 0 {
            return Err(anyhow::anyhow!("💀 Invalid model vocabulary"));
        }
        let n_ctx = llama.n_ctx as usize;
        let shifting = cluaiz_core::Settings::current().optimization.context_shifting;
        // llama-server turns context shift and cache reuse off when the memory cannot move positions
        // (sliding-window / recurrent caches) and for multimodal prompts; quantized keys cannot move either,
        // though llama_memory_can_shift says they can
        let can_shift = !is_media && llama.keys_can_shift && llama_cpp::llama_memory_can_shift(mem);
        // BOS the llama.cpp way: its chat template engine strips the BOS text from the rendered prompt and
        // the tokenizer adds the BOS token when the model asks for it (llama_vocab_get_add_bos). A
        // continuation (pivot) is appended to the existing context, so it gets none.
        let add_bos = llama_cpp::llama_vocab_get_add_bos(vocab);
        let add_special = !is_pivot && add_bos;
        let gen_reserve = cluaiz_core::answer_reserve(max_tokens, n_ctx);
        // Room kept free when a prompt is fitted: the answer's reserve, twice that for a model that thinks
        // before answering (the thinking budget is taken from the same room)
        let fit_reserve = if think.thinks() { (gen_reserve * 2).min(n_ctx / 2) } else { gen_reserve };
        let mut report = ContextReport { n_ctx, stop: "eos", kv_reuse: "prefix", ..Default::default() };

        // Native tool calls; image and audio prompts too (the media parts are markers in the text).
        // Continuations keep the inline form.
        let (native_tools, parse_tools, tool_choice) = match request.tools.clone().filter(|_| !is_pivot) {
            Some((tools, parse, choice)) => (Some(tools), parse, choice),
            None => (None, false, None),
        };
        if native_tools.is_some() && llama.chat_tools_for(dna.chat_template.as_deref()).is_none() {
            tracing::warn!("⚠️ [NativeTools] llama.cpp could not parse the template for tool use; tools go inline");
        }
        // Without tools the answer is read by llama.cpp's parser too, as llama-server reads every answer:
        // a format with more than thinking tags (gpt-oss channels) leaves only the text
        let parse_answer = native_tools.is_none() && !is_media && !is_pivot && llama.chat_tools_for(dna.chat_template.as_deref()).is_some();
        // The answer's JSON schema goes into the template call, with or without tools, as llama-server
        // passes response_format (server-common.cpp `inputs.json_schema`), so llama.cpp builds one strict
        // grammar for the thinking block and the answer. Not while tools can be called (owner decision,
        // 2026-11-25): one strict grammar let small models write the schema's JSON instead of a call
        // (weather question on 2026-11-24: 10 / 10 get_weather calls before 9dde6a3e, 0 / 10 after).
        let tools_callable = native_tools.is_some() && tool_choice.as_deref() != Some("none");
        let template_schema = match &request.output {
            Some(cluaiz_core::OutputConstraint::JsonSchema(schema)) if !tools_callable && (native_tools.is_some() || parse_answer) => Some(schema.clone()),
            _ => None,
        };
        let renderer = Renderer {
            dna,
            native_tools: native_tools.clone(),
            tool_choice: tool_choice.clone(),
            template_schema: template_schema.clone(),
            enable_thinking: think.enable,
            is_pivot,
            think_end_tag: think.end_tag.clone(),
            parse_answer,
            native_apply: std::cell::RefCell::new(None),
        };
        let mut formatted_prompt = renderer.render(llama, &messages)?;
        // A message the template did not show (it has no place for that role or field)
        if !is_media {
            report.template_dropped = cluaiz_core::tool_calls::missing_messages(&formatted_prompt, &messages);
            if !report.template_dropped.is_empty() {
                tracing::warn!("⚠️ [NativeTemplate] The chat template did not show messages {:?}", report.template_dropped);
            }
        }
        let mut prompt_tokens = Vec::new();
        if !is_media {
            let room = super::fit::Room { n_ctx, fit_reserve, gen_reserve, shifting, can_shift, add_special };
            (formatted_prompt, prompt_tokens) = super::fit::fit_prompt(llama, &renderer, vocab, &mut messages, formatted_prompt, &room, is_pivot, &mut report)?;
        }
        let prompt_opens_thinking = think.prompt_opens(&formatted_prompt, is_pivot);

        let mut safe_batch = SafeBatch { batch: llama_cpp::llama_batch_init(llama.n_batch as i32, 0, 1) };
        // Wall clock of the prompt decodes (with MTP the prompt numbers are this)
        let mut prefill_started = std::time::Instant::now();
        let (full_prompt_tokens, n_cur) = if let Some((input, projector)) = media {
            let prefill = input.evaluate(projector, llama, max_tokens, &mut messages, |l: &NativeLlama, m: &[(String, String)]| renderer.render(l, m))?;
            report = prefill.context;
            (prefill.text_tokens, prefill.positions)
        } else {
            let input = PrefillInput {
                cached: last_prefilled_tokens,
                prompt_tokens: &prompt_tokens,
                is_pivot,
                n_ctx,
                fit_reserve,
                add_bos,
                can_shift,
                shifting,
                kv_reuse: request.kv_reuse.as_deref(),
                background: request.background,
                cancel,
                seq_id,
            };
            match super::prefill::prefill_text(llama, &mut safe_batch.batch, &input, &mut report)? {
                Prefilled::Ready { tokens, n_cur, started } => {
                    prefill_started = started;
                    (tokens, n_cur)
                }
                Prefilled::Stopped(cached) => {
                    report.stop = "cancel";
                    report.n_tokens = cached.len();
                    info!("🛑 [NativeStream] Stopped while processing the prompt; {} cached tokens kept", cached.len());
                    llama.slot_mut(seq_id).last_context = Some(report);
                    return Ok(cached);
                }
            }
        };
        if request.return_prompt {
            report.prompt = Some(formatted_prompt.clone());
        }
        report.prompt_tokens = n_cur.max(0) as usize;
        report.processed_tokens = report.prompt_tokens.saturating_sub(report.cache_n);
        let n_vocab = llama_cpp::llama_vocab_n_tokens(vocab);
        let shape = Shape {
            native_apply: renderer.native_apply.borrow().clone(),
            native_tools: native_tools.is_some(),
            parse_tools,
            parse_answer,
            tools_callable,
            template_schema: template_schema.is_some(),
            tool_choice: tool_choice.as_deref(),
        };
        let mut cons = Constraints::build(llama, dna, vocab, &request, shape, &full_prompt_tokens)?;
        cluaiz_core::live::start();
        let room = n_ctx.saturating_sub(n_cur.max(0) as usize + gen_reserve);
        let (thinking_budget, limit) = think.limit(llama, &request, room);
        let close_text = think.close_text(request.budget_message.as_deref());
        let (root, reasoning) = crate::ffi::reasoning::ReasoningHandle::wrap(
            cons.sampler.sampler,
            vocab,
            (&think.start_tag, &think.end_tag, &close_text),
            limit.tokens + limit.grace,
            prompt_opens_thinking,
        )?;
        cons.sampler.sampler = root;
        let rules = Rules {
            think_start_tag: &think.start_tag,
            think_end_tag: &think.end_tag,
            suppress_thinking: think.suppress,
            native_parser: cons.native_parser.as_ref(),
            native_tools: native_tools.is_some(),
            additional_stops: &cons.additional_stops,
            req_stops: &request.stops,
            template_strict: cons.template_strict,
            grammar_lazy: cons.grammar_lazy,
        };
        let mut seq = Sequence::new(full_prompt_tokens, n_cur, report, Output::new(&rules));
        // The prompt's own thinking end tag (thinking off) is not output: nothing to replay
        set_grammar(&mut seq.grammar_active, cons.tool_grammar, vocab, cons.template_strict || !prompt_opens_thinking, "");
        if prompt_opens_thinking {
            seq.think.in_block = true;
            if !think.suppress {
                let _ = callback(think.start_tag.clone());
            }
        }
        let gen = Gen {
            max_tokens,
            n_ctx,
            add_bos,
            can_shift,
            shifting,
            is_media,
            vocab,
            n_vocab,
            max_think_tokens: limit.tokens,
            grace: limit.grace,
            skip_reasoning,
            cancel,
            seq_id,
        };
        super::decode::generate(llama, &mut seq, &mut safe_batch.batch, &gen, &cons, &rules, &reasoning, !is_media && !is_pivot, prefill_started, &mut *callback)?;
        let stop = seq.report.stop;
        seq.output.finish(stop, &rules, &mut *callback);

        llama.slot_mut(seq_id).last_thinking = seq.think.thought.then(|| crate::native::core::ThinkingReport {
            effort: thinking_budget,
            budget_tokens: limit.tokens,
            capped: limit.capped,
            used_tokens: seq.think.tokens,
            ended_by: seq.ended_by,
        });
        let t = llama.timings();
        // Remembered for Auto effort; very short answers give a noisy speed and are skipped
        if t.predicted_n >= MIN_TOKENS_FOR_SPEED && t.predicted_per_second > 0.0 {
            llama.decode_per_second = Some(t.predicted_per_second);
        }
        info!(
            "⏱️ [NativeStream] llama.cpp timings: prompt {} tokens in {:.0} ms ({:.2} t/s) | generation {} tokens in {:.0} ms ({:.2} t/s)",
            t.prompt_n, t.prompt_ms, t.prompt_per_second, t.predicted_n, t.predicted_ms, t.predicted_per_second
        );
        let mut history = seq.history;
        let mut report = seq.report;
        history.truncate(seq.n_cur as usize);
        report.n_tokens = seq.n_cur.max(0) as usize;
        info!(
            "🧠 [Context] prompt {} tokens ({} from the cache) | context {} of {} | stop {}{}",
            report.prompt_tokens,
            report.cache_n,
            report.n_tokens,
            n_ctx,
            report.stop,
            if report.truncated { " | truncated" } else { "" }
        );
        llama.slot_mut(seq_id).last_context = Some(report);
        Ok(history)
    }
}
