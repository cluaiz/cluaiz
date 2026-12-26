//! The generation loop of one sequence: sample, check the end, emit the text, keep the context in room
//! (shift or stop), decode the token with MTP's guesses in one batch, and sample again.

use super::constraints::Constraints;
use super::output::{Flow, Rules};
use super::sequence::{set_grammar, Sequence};
use crate::ffi::llama_cpp;
use crate::native::core::NativeLlama;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::ffi::reasoning::ReasoningHandle;
use crate::native::speculative::MtpDrafter;
use tracing::info;

/// What stays fixed while one sequence generates
pub(super) struct Gen<'a> {
    pub max_tokens: usize,
    pub n_ctx: usize,
    pub add_bos: bool,
    pub can_shift: bool,
    pub shifting: cluaiz_core::ContextShiftingMode,
    pub is_media: bool,
    pub vocab: *const std::ffi::c_void,
    pub n_vocab: i32,
    /// Thinking budget and the line-end grace after it
    pub max_think_tokens: usize,
    pub grace: usize,
    pub skip_reasoning: Option<&'a AtomicBool>,
    pub cancel: Option<&'a AtomicBool>,
    /// The slot's KV sequence id
    pub seq_id: i32,
}

/// One step of the sequence: sample, emit, decode
///
/// # Safety
/// `llama` holds a loaded model and context; `batch` has room for `llama.n_batch` tokens; `cons` and
/// `reasoning` belong to this generation.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn generate(
    llama: &mut NativeLlama,
    seq: &mut Sequence,
    batch: &mut llama_cpp::LlamaBatch,
    gen: &Gen,
    cons: &Constraints,
    rules: &Rules,
    reasoning: &crate::ffi::reasoning::ReasoningHandle,
    mtp_allowed: bool,
    prefill_started: std::time::Instant,
    callback: &mut dyn FnMut(String) -> bool,
) -> anyhow::Result<()> {
    let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
    let (n_ctx, max_tokens) = (gen.n_ctx, gen.max_tokens);

    // MTP (not with media in the prompt: the drafter did not see it)
    // MTP's drafter follows one sequence: the first slot's
    let mut mtp = llama.mtp.as_ref().filter(|_| mtp_allowed && gen.seq_id == crate::native::context::FIRST_SLOT);
    if let Some(m) = mtp {
        m.begin(&seq.history);
    }
    let mtp_before = mtp.map(|m| m.totals());
    // With MTP the prompt numbers are the wall clock of the prompt work: the target's decodes and the
    // drafter reading every chunk (its cost on long prompts), up to the moment the last chunk has
    // finished on the device. llama.cpp's counters see only the target's decodes, and only after a
    // synchronize, so they missed chunks (0.0 t/s in a split placement). The generation is timed here too
    // (see `Slot::mtp_timings`)
    if mtp.is_some() && !llama_cpp::llama_synchronize(llama.ctx_ptr) {
        anyhow::bail!("The device failed while it read the prompt");
    }
    let prompt_timings = mtp.map(|_| {
        let ms = prefill_started.elapsed().as_secs_f64() * 1000.0;
        let n = seq.report.processed_tokens as i32;
        crate::native::core::GenerationTimings { prompt_n: n, prompt_ms: ms, prompt_per_second: if ms > 0.0 { n as f64 * 1000.0 / ms } else { 0.0 }, ..Default::default() }
    });
    let generation_started = std::time::Instant::now();
    seq.guard = super::mtp_guard::Guard::new(mtp.is_some() && llama.mtp_guard);

    let mut next_token_id = first_token(llama.ctx_ptr, seq, gen, cons, reasoning)?;
    tracing::debug!("🎲 [NativeStream] Initial sampled token_id: {}", next_token_id);

    loop {
        if !before_token(llama, seq, gen, cons, rules, reasoning, &mut next_token_id)? {
            break;
        }
        if !keep_token(llama.ctx_ptr, &mut llama.slots[gen.seq_id as usize].checkpoints, seq, gen, cons, rules, next_token_id, &mut mtp, callback) {
            break;
        }
        // MTP: the token just handled was the next guess and the target agrees: it is in the KV already,
        // and the next token's logits are the next row of the same decode
        let mut in_kv = false;
        if let Some((draft, next)) = seq.check.as_mut() {
            let j = *next;
            if j < draft.len() && next_token_id == draft[j] {
                seq.n_cur += 1;
                *next += 1;
                seq.row = *next as i32;
                in_kv = true;
            } else {
                // Refused at j (or j == all guesses: every one agreed and this token is the extra one):
                // the KV keeps the agreed guesses, the rest goes
                let refused = j < draft.len();
                seq.check = None;
                if let Some(m) = mtp {
                    m.accept(j);
                    m.seq_rm(seq.n_cur);
                }
                if refused && !llama_cpp::llama_memory_seq_rm(mem, gen.seq_id, seq.n_cur, -1) {
                    tracing::error!("❌ [MTP] The target could not drop refused guesses at {}", seq.n_cur);
                    seq.report.stop = "error";
                    break;
                }
            }
        }
        if !in_kv {
            // MTP guard: the step that ends here goes into its span; judge when enough was drafted
            let mut probing = false;
            if seq.guard.on && mtp.is_some() {
                match seq.guard.step(seq.tokens_out) {
                    super::mtp_guard::GuardStep::Stop => {
                        if let Some(m) = mtp.take() {
                            m.seq_rm(seq.n_cur);
                        }
                    }
                    super::mtp_guard::GuardStep::Go { probing: p } => probing = p,
                }
            }
            // Guesses for after this token, as many as fit the context and the answer left
            let draft = match mtp {
                Some(m) => {
                    let room = n_ctx as i32 - seq.n_cur - 3;
                    let left = max_tokens as i32 - seq.n_gen;
                    let n_max = if probing { 0 } else { m.n_max().min(room).min(left) };
                    let draft = if n_max > 0 { m.draft(seq.n_cur, next_token_id, &seq.history[..seq.history.len().saturating_sub(1)], n_max) } else { Vec::new() };
                    // What the drafter wrote from this token on is decoded again with the target's rows
                    m.seq_rm(seq.n_cur);
                    draft
                }
                None => Vec::new(),
            };
            // The token, then the guesses, each with its logits: one decode checks them all
            let batch_tokens: Vec<i32> = std::iter::once(next_token_id).chain(draft.iter().copied()).collect();
            for (i, token) in batch_tokens.iter().enumerate() {
                *batch.token.add(i) = *token;
                *batch.pos.add(i) = seq.n_cur + i as i32;
                *batch.n_seq_id.add(i) = 1;
                *(*batch.seq_id.add(i)).add(0) = gen.seq_id;
                *batch.logits.add(i) = 1;
            }
            batch.n_tokens = batch_tokens.len() as i32;
            let code = llama_cpp::llama_decode(llama.ctx_ptr, *batch);
            if code != 0 {
                if gen.is_media {
                    anyhow::bail!("Media generation decode failed at position {}", seq.n_cur);
                }
                if let Some(error) = fatal_decode(code) {
                    return Err(error);
                }
                tracing::error!("❌ [NativeStream] llama_decode failed at position {}", seq.n_cur);
                seq.report.stop = "error";
                break;
            }
            if let Some(m) = mtp {
                if !m.process_run_all(&batch_tokens, seq.n_cur) {
                    tracing::warn!("🔮 [MTP] The drafter could not read the target's decode; no more guesses in this answer");
                    mtp = None;
                }
            }
            seq.n_cur += 1;
            if draft.is_empty() {
                seq.row = -1;
            } else {
                seq.check = Some((draft, 0));
                seq.row = 0;
            }
        }
        next_token_id = next_token(llama.ctx_ptr, seq, gen, cons, reasoning)?;
    }

    // Guesses left unchecked when generation stopped leave the KV
    if seq.check.is_some() {
        if let Some(m) = mtp {
            m.seq_rm(seq.n_cur);
        }
        llama_cpp::llama_memory_seq_rm(mem, gen.seq_id, seq.n_cur, -1);
    }
    if let (Some(m), Some(before)) = (llama.mtp.as_ref(), mtp_before) {
        if let Some(timings) = super::mtp_guard::report(m, before, seq, prompt_timings, generation_started) {
            llama.slots[gen.seq_id as usize].mtp_timings = Some(timings);
        }
    }
    Ok(())
}

/// The error of a request whose decode failed for good (llama.h: below 0; it threw: `DECODE_THREW`). Without it
/// the client would take the text so far for the whole answer. None for the codes above 0, where the context is
/// still sound (1: no room for the token): the answer then ends with what there is.
pub(crate) fn fatal_decode(code: i32) -> Option<anyhow::Error> {
    (code < 0).then(|| anyhow::anyhow!("The answer was stopped: llama.cpp could not compute its next token (code {code})"))
}

/// The first token of the answer, from the prompt's last logits
///
/// # Safety
/// `ctx` holds the logits of the sequence's last prompt token; `cons` and `reasoning` belong to it.
pub(super) unsafe fn first_token(ctx: *mut std::ffi::c_void, seq: &mut Sequence, gen: &Gen, cons: &Constraints, reasoning: &ReasoningHandle) -> anyhow::Result<i32> {
    reasoning.poll(skip_requested(seq, gen), false, &mut seq.ended_by);
    crate::native::sampler::sample_token(cons.sampler.sampler, cons.checked_grammar, ctx, gen.n_vocab)
}

/// The next token, from the sequence's row of the last decode. A spent budget closes thinking at the
/// end of a line (the hard limit budget + grace is the sampler's own backstop).
///
/// # Safety
/// The last decode gave logits for `seq.row`; `cons` and `reasoning` belong to the sequence.
pub(super) unsafe fn next_token(ctx: *mut std::ffi::c_void, seq: &mut Sequence, gen: &Gen, cons: &Constraints, reasoning: &ReasoningHandle) -> anyhow::Result<i32> {
    reasoning.follow(seq.think.in_block);
    let line_done = seq.think.line_end && gen.grace > 0 && seq.think.tokens >= gen.max_think_tokens;
    reasoning.poll(skip_requested(seq, gen), line_done, &mut seq.ended_by);
    seq.think.line_end = false;
    crate::native::sampler::sample_token_at(cons.sampler.sampler, cons.checked_grammar, ctx, gen.n_vocab, seq.row)
}

/// Only while thinking is open: the gate alone also counts from a thinking tag in a call's arguments on
fn skip_requested(seq: &Sequence, gen: &Gen) -> bool {
    seq.think.in_block && gen.skip_reasoning.is_some_and(|signal| signal.load(Ordering::Acquire))
}

/// Before `token` is kept: the answer's limit, a stop, the model's end. A model that ends inside its
/// thinking has its thinking closed once and `token` is sampled again from the same row. false: the
/// answer ends here (`seq.report.stop` says why, "eos" stays for the model's end). Err: the samplers
/// failed; only this request ends.
///
/// # Safety
/// The logits of `seq.row` are still those of the last decode.
pub(super) unsafe fn before_token(llama: &NativeLlama, seq: &mut Sequence, gen: &Gen, cons: &Constraints, rules: &Rules, reasoning: &ReasoningHandle, token: &mut i32) -> anyhow::Result<bool> {
    loop {
        if seq.n_gen >= gen.max_tokens as i32 {
            seq.report.stop = "limit";
            return Ok(false);
        }
        // Checked on every token: while a tool call is being written nothing reaches the callback, so a
        // stop asked for then would wait for the whole call
        if llama.interrupt_signal.load(Ordering::SeqCst) || gen.cancel.unwrap_or(&cluaiz_core::GLOBAL_CANCEL_SIGNAL).load(Ordering::SeqCst) {
            seq.report.stop = "cancel";
            return Ok(false);
        }
        // Upstream standard: check if token is end of generation
        if !llama_cpp::llama_vocab_is_eog(gen.vocab, *token) {
            return Ok(true);
        }
        if close_open_thinking(seq, rules, reasoning) {
            *token = crate::native::sampler::sample_token_at(cons.sampler.sampler, cons.checked_grammar, llama.ctx_ptr, gen.n_vocab, seq.row)?;
            continue;
        }
        tracing::info!("🛑 [NativeStream] EOG reached for token={}. Gracefully terminating generation.", *token);
        return Ok(false);
    }
}

/// The model ended while its thinking was still open: its answer is inside the thinking, where no parser
/// takes it and the user sees nothing. Thinking is closed for it once, as the thinking budget closes it
/// (llama.cpp's reasoning sampler writes the template's end tag), and the model goes on outside it. false:
/// nothing is open, or a grammar refuses that text (`ReasoningHandle::force`): the end the model chose is
/// then the end of the answer.
///
/// # Safety
/// `reasoning` belongs to this sequence's live samplers.
pub(super) unsafe fn close_open_thinking(seq: &mut Sequence, rules: &Rules, reasoning: &ReasoningHandle) -> bool {
    let closed = seq.think.in_block && !rules.think_end_tag.is_empty() && !seq.closed_open_thinking && reasoning.force();
    if closed {
        seq.closed_open_thinking = true;
        seq.ended_by = "closed";
        info!("🧠 [NativeStream] The model ended inside its thinking; thinking closed so it answers outside it");
    }
    closed
}

/// Keeps `token`: the history, the text sent out, the thinking counts, room in the context for the next
/// one. false: the answer ends here.
///
/// # Safety
/// `ctx` is the context the sequence generates in; `checkpoints` are its slot's.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn keep_token(
    ctx: *mut std::ffi::c_void,
    checkpoints: &mut Vec<crate::native::context::Checkpoint>,
    seq: &mut Sequence,
    gen: &Gen,
    cons: &Constraints,
    rules: &Rules,
    token: i32,
    mtp: &mut Option<&MtpDrafter>,
    callback: &mut dyn FnMut(String) -> bool,
) -> bool {
    // sample_token already accepted this token into the chain (penalties see it once)
    seq.history.push(token);
    seq.tokens_out += 1;
    let vocab = gen.vocab;
    let Sequence { output, think, grammar_active, .. } = &mut *seq;
    let mut wake = |active: bool, replay: &str| set_grammar(grammar_active, cons.tool_grammar, vocab, active, replay);
    if let Flow::Stop(reason) = output.push_token(vocab, token, think, rules, &mut wake, callback) {
        seq.report.stop = reason;
        return false;
    }
    cluaiz_core::live::token();
    if seq.think.in_block {
        seq.think.tokens += 1;
        seq.think.thought = true;
    } else {
        seq.n_gen += 1;
    }
    super::context_shift::keep_room(ctx, checkpoints, seq, gen, mtp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failed decode is an error of the request, not a short answer; a full context still ends the answer
    #[test]
    fn a_decode_that_failed_for_good_is_an_error() {
        assert!(fatal_decode(1).is_none() && fatal_decode(2).is_none());
        for code in [-1, -2, llama_cpp::DECODE_THREW] {
            assert!(fatal_decode(code).unwrap().to_string().contains(&code.to_string()));
        }
    }
}
