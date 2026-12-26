//! One request from start to end: read it, render and fit the prompt, bring the KV in line (text or
//! media prefill), build the answer's constraints (`start`), generate, and report what happened
//! (`finish`). A request alone on the model (`run`) generates with `decode::generate`; requests that
//! share the model step together in `crate::native::batch`, between the same `prepare`, `Prepared::read`,
//! `Prepared::complete` and `finish`; `start` is the first three of them without anything in between.

use super::constraints::{Constraints, Shape};
use super::decode::Gen;
use super::output::{Output, Rules};
use super::prefill::{begin_text, PrefillInput, Read, Reading, BACKGROUND_PROMPT_CHUNK};
use super::request::Request;
use super::sequence::{set_grammar, Sequence};
use super::template::Renderer;
use super::thinking::ThinkPlan;
use super::StreamOptions;
use crate::ffi::llama_cpp;
use crate::ffi::reasoning::ReasoningHandle;
use crate::native::context::SafeBatch;
use crate::native::core::{ContextReport, GenerationTimings, NativeLlama};
use crate::native::media::{MediaInput, Projector};
use cluaiz_core::chat::Turn;
use cluaiz_models::types::StructuralDNA;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

/// An answer shorter than this does not update the decode speed Auto effort uses (start-up costs
/// dominate a few tokens)
const MIN_TOKENS_FOR_SPEED: i32 = 32;

/// One request after its prompt is in the KV: everything its generation reads and changes. It owns the
/// request, the thinking plan and the samplers, so several of them can be held at once (one per slot).
pub(crate) struct Active {
    request: Request,
    think: ThinkPlan,
    cons: Constraints,
    reasoning: ReasoningHandle,
    pub(super) seq: Sequence,
    native_tools: bool,
    max_tokens: usize,
    n_ctx: usize,
    add_bos: bool,
    can_shift: bool,
    shifting: cluaiz_core::ContextShiftingMode,
    is_media: bool,
    vocab: *const std::ffi::c_void,
    n_vocab: i32,
    limit: cluaiz_core::ThinkingLimit,
    thinking_budget: cluaiz_core::ThinkingBudget,
    mtp_allowed: bool,
    prefill_started: std::time::Instant,
    pub(crate) seq_id: i32,
}

/// How `start` ended
pub(crate) enum Started {
    /// The prompt is in the KV; the first token is sampled by the generation
    Ready(Box<Active>),
    /// A stop came while the prompt was processed: the KV keeps these tokens
    Stopped(Vec<i32>),
}

/// One request whose prompt is on its way into the KV. It owns the request, so that other requests can take
/// their steps between two chunks of its prompt.
pub(crate) struct Prepared {
    request: Request,
    think: ThinkPlan,
    reading: Option<Reading>,
    /// The tokens and positions of a media prompt, which is evaluated as a whole
    media: Option<(Vec<i32>, i32)>,
    report: ContextReport,
    formatted_prompt: String,
    prompt_opens_thinking: bool,
    native_apply: Option<serde_json::Value>,
    native_tools: bool,
    parse_tools: bool,
    parse_answer: bool,
    tools_callable: bool,
    template_schema: bool,
    tool_choice: Option<String>,
    max_tokens: usize,
    n_ctx: usize,
    gen_reserve: usize,
    add_bos: bool,
    can_shift: bool,
    shifting: cluaiz_core::ContextShiftingMode,
    vocab: *const std::ffi::c_void,
    prefill_started: std::time::Instant,
    pub(crate) seq_id: i32,
}

/// The rules the text side follows, read from what the request owns
pub(super) fn rules_of<'a>(think: &'a ThinkPlan, cons: &'a Constraints, request: &'a Request, native_tools: bool) -> Rules<'a> {
    Rules {
        think_start_tag: &think.start_tag,
        think_end_tag: &think.end_tag,
        also_ends: &think.also_ends,
        suppress_thinking: think.suppress,
        native_parser: cons.native_parser.as_ref(),
        native_tools,
        additional_stops: &cons.additional_stops,
        req_stops: &request.stops,
        template_strict: cons.template_strict,
        grammar_lazy: cons.grammar_lazy,
    }
}

impl Active {
    /// Whose turn this request is
    pub(crate) fn turn(&self) -> Turn {
        self.request.turn
    }

    /// What stays fixed while this request generates
    pub(super) fn gen<'a>(&self, skip_reasoning: Option<&'a AtomicBool>, cancel: Option<&'a AtomicBool>) -> Gen<'a> {
        Gen {
            max_tokens: self.max_tokens,
            n_ctx: self.n_ctx,
            add_bos: self.add_bos,
            can_shift: self.can_shift,
            shifting: self.shifting,
            is_media: self.is_media,
            vocab: self.vocab,
            n_vocab: self.n_vocab,
            max_think_tokens: self.limit.tokens,
            grace: self.limit.grace,
            skip_reasoning,
            cancel,
            seq_id: self.seq_id,
        }
    }

    /// The parts one generation step reads: the sequence (changed), its constraints, rules and reasoning
    pub(super) fn parts(&mut self) -> (&mut Sequence, &Constraints, Rules<'_>, &ReasoningHandle) {
        let rules = rules_of(&self.think, &self.cons, &self.request, self.native_tools);
        (&mut self.seq, &self.cons, rules, &self.reasoning)
    }
}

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
    // SAFETY: exclusively borrowed, initialized model/context; native batch/sampler owners retain their
    // allocations through every decode and release them once.
    unsafe {
        let mut safe_batch = SafeBatch { batch: llama_cpp::llama_batch_init(llama.n_batch as i32, 0, 1) };
        let mut active = match start(llama, prompt, max_tokens, dna, last_prefilled_tokens, &mut *callback, media, cancel, seq_id, &mut safe_batch.batch)? {
            Started::Ready(active) => active,
            Started::Stopped(cached) => return Ok(cached),
        };
        let gen = active.gen(skip_reasoning, cancel);
        let (mtp_allowed, prefill_started) = (active.mtp_allowed, active.prefill_started);
        let (seq, cons, rules, reasoning) = active.parts();
        super::decode::generate(llama, seq, &mut safe_batch.batch, &gen, cons, &rules, reasoning, mtp_allowed, prefill_started, &mut *callback)?;
        Ok(finish(llama, *active, None, &mut *callback))
    }
}

/// Reads the request, brings its prompt into the slot's KV in one go and builds the answer's constraints
///
/// # Safety
/// `llama` holds a loaded model and context; `batch` has room for `llama.n_batch` tokens.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn start(
    llama: &mut NativeLlama,
    prompt: &str,
    max_tokens: usize,
    dna: &StructuralDNA,
    last_prefilled_tokens: &[i32],
    callback: &mut dyn FnMut(String) -> bool,
    media: Option<(&mut MediaInput, &mut Projector)>,
    cancel: Option<&AtomicBool>,
    seq_id: i32,
    batch: &mut llama_cpp::LlamaBatch,
) -> anyhow::Result<Started> {
    let mut prepared = prepare(llama, prompt, max_tokens, dna, last_prefilled_tokens, media, seq_id)?;
    let cap = if prepared.turn() == Turn::Job { BACKGROUND_PROMPT_CHUNK } else { usize::MAX };
    loop {
        match prepared.read(llama, batch, cap, cancel)? {
            Read::More => {}
            Read::Ready => return Ok(Started::Ready(Box::new(prepared.complete(llama, dna, callback)?))),
            Read::Stopped => return Ok(Started::Stopped(prepared.stopped(llama))),
        }
    }
}

/// Reads the request, renders and fits its prompt and drops from the slot's KV what the prompt does not
/// start with. The prompt itself is processed by `Prepared::read`; a media prompt is processed here.
///
/// # Safety
/// `llama` holds a loaded model and context.
pub(crate) unsafe fn prepare(
    llama: &mut NativeLlama,
    prompt: &str,
    max_tokens: usize,
    dna: &StructuralDNA,
    last_prefilled_tokens: &[i32],
    media: Option<(&mut MediaInput, &mut Projector)>,
    seq_id: i32,
) -> anyhow::Result<Prepared> {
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
    {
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
            parallel_tool_calls: request.parallel_tool_calls,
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

        // Wall clock of the prompt decodes (with MTP the prompt numbers are this)
        let mut prefill_started = std::time::Instant::now();
        let (reading, media) = if let Some((input, projector)) = media {
            let prefill = input.evaluate(projector, llama, max_tokens, &mut messages, |l: &NativeLlama, m: &[(String, String)]| renderer.render(l, m))?;
            report = prefill.context;
            (None, Some((prefill.text_tokens, prefill.positions)))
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
                seq_id,
            };
            let reading = begin_text(llama, &input, &mut report)?;
            prefill_started = reading.started;
            (Some(reading), None)
        };
        let native_apply = renderer.native_apply.borrow().clone();
        Ok(Prepared {
            request,
            think,
            reading,
            media,
            report,
            formatted_prompt,
            prompt_opens_thinking,
            native_apply,
            native_tools: native_tools.is_some(),
            parse_tools,
            parse_answer,
            tools_callable,
            template_schema: template_schema.is_some(),
            tool_choice,
            max_tokens,
            n_ctx,
            gen_reserve,
            add_bos,
            can_shift,
            shifting,
            vocab,
            prefill_started,
            seq_id,
        })
    }
}

impl Prepared {
    /// Whose prompt this is, for the order of the prompts in shared steps
    pub(crate) fn turn(&self) -> Turn {
        self.request.turn
    }

    /// Processes the next chunk of the prompt, `cap` tokens at most
    ///
    /// # Safety
    /// `llama` is the model and context of `prepare`, whose sequence `seq_id` nobody else has changed;
    /// `batch` has room for `llama.n_batch` tokens.
    pub(crate) unsafe fn read(&mut self, llama: &mut NativeLlama, batch: &mut llama_cpp::LlamaBatch, cap: usize, cancel: Option<&AtomicBool>) -> anyhow::Result<Read> {
        match &mut self.reading {
            Some(reading) => reading.next(llama, batch, cap, cancel, &mut self.report),
            None => Ok(Read::Ready),
        }
    }

    /// Prompt tokens that are still to be processed
    pub(crate) fn left(&self) -> usize {
        self.reading.as_ref().map_or(0, Reading::left)
    }

    /// Ends a request that was stopped while its prompt was processed (`Read::Stopped`); returns the
    /// tokens the KV keeps
    pub(crate) fn stopped(self, llama: &mut NativeLlama) -> Vec<i32> {
        let Prepared { mut report, reading, seq_id, .. } = self;
        let cached = reading.map(|r| r.tokens).unwrap_or_default();
        report.stop = "cancel";
        report.n_tokens = cached.len();
        info!("🛑 [NativeStream] Stopped while processing the prompt; {} cached tokens kept", cached.len());
        llama.slot_mut(seq_id).last_context = Some(report);
        cached
    }

    /// Builds the answer's constraints when the prompt is in the KV (`Read::Ready`)
    ///
    /// # Safety
    /// `llama` and `dna` are those of `prepare`.
    pub(crate) unsafe fn complete(self, llama: &mut NativeLlama, dna: &StructuralDNA, callback: &mut dyn FnMut(String) -> bool) -> anyhow::Result<Active> {
        let Prepared {
            request, mut think, reading, media, mut report, formatted_prompt, prompt_opens_thinking, native_apply, native_tools, parse_tools, parse_answer,
            tools_callable, template_schema, tool_choice, max_tokens, n_ctx, gen_reserve, add_bos, can_shift, shifting, vocab, prefill_started, seq_id,
        } = self;
        let is_media = media.is_some();
        let is_pivot = request.is_pivot;
        let (full_prompt_tokens, n_cur) = media.unwrap_or_else(|| {
            let tokens = reading.map(|r| r.tokens).unwrap_or_default();
            let n_cur = tokens.len() as i32;
            (tokens, n_cur)
        });
        if request.return_prompt {
            report.prompt = Some(formatted_prompt);
        }
        report.prompt_tokens = n_cur.max(0) as usize;
        report.processed_tokens = report.prompt_tokens.saturating_sub(report.cache_n);
        let n_vocab = llama_cpp::llama_vocab_n_tokens(vocab);
        if let Some(apply) = &native_apply {
            think.read_end_tags(apply);
        }
        let shape = Shape { native_apply, native_tools, parse_tools, parse_answer, tools_callable, template_schema, tool_choice: tool_choice.as_deref() };
        let mut cons = Constraints::build(llama, dna, vocab, &request, shape, &full_prompt_tokens)?;
        if cons.native_parser.is_none() {
            // Nobody reads a tool call out of the text: only the end tag ends thinking
            think.also_ends.clear();
        }
        cluaiz_core::live::start();
        let room = n_ctx.saturating_sub(n_cur.max(0) as usize + gen_reserve);
        let (thinking_budget, limit) = think.limit(llama, &request, room);
        let close_text = think.close_text(request.budget_message.as_deref());
        let (root, reasoning) = crate::ffi::reasoning::ReasoningHandle::wrap(
            cons.sampler.sampler,
            vocab,
            cons.tool_grammar,
            crate::ffi::reasoning::ThinkTags { start: &think.start_tag, end: &think.end_tag, also_ends: &think.also_ends, forced: &close_text },
            limit.tokens + limit.grace,
            prompt_opens_thinking,
        )?;
        cons.sampler.sampler = root;
        let mut seq = Sequence::new(full_prompt_tokens, n_cur, report, Output::new(&rules_of(&think, &cons, &request, native_tools)));
        // The prompt's own thinking end tag (thinking off) is not output: nothing to replay
        set_grammar(&mut seq.grammar_active, cons.tool_grammar, vocab, cons.template_strict || !prompt_opens_thinking, "");
        if prompt_opens_thinking {
            seq.think.in_block = true;
            if !think.suppress {
                let _ = callback(think.start_tag.clone());
            }
        }
        Ok(Active {
            request,
            think,
            cons,
            reasoning,
            seq,
            native_tools,
            max_tokens,
            n_ctx,
            add_bos,
            can_shift,
            shifting,
            is_media,
            vocab,
            n_vocab,
            limit,
            thinking_budget,
            mtp_allowed: !is_media && !is_pivot,
            prefill_started,
            seq_id,
        })
    }
}

/// Ends the answer's text and keeps its reports in the slot; returns the tokens the KV holds. `measured`
/// are the request's own timings when it shared the model (llama.cpp's counters cover every slot then).
///
/// # Safety
/// `llama` is the model and context `active` generated in.
pub(crate) unsafe fn finish(
    llama: &mut NativeLlama,
    active: Active,
    measured: Option<GenerationTimings>,
    callback: &mut dyn FnMut(String) -> bool,
) -> Vec<i32> {
    let Active { request, think, cons, mut seq, native_tools, n_ctx, limit, thinking_budget, seq_id, .. } = active;
    {
        let stop = seq.report.stop;
        seq.output.finish(stop, &rules_of(&think, &cons, &request, native_tools), &mut *callback);

        llama.slot_mut(seq_id).last_thinking = seq.think.thought.then(|| crate::native::core::ThinkingReport {
            effort: thinking_budget,
            budget_tokens: limit.tokens,
            capped: limit.capped,
            used_tokens: seq.think.tokens,
            ended_by: seq.ended_by,
        });
        let t = measured.unwrap_or_else(|| llama.timings());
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
        history
    }
}
