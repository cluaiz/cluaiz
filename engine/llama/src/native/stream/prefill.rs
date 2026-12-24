//! A text prompt into the KV: what the context already holds is reused (the common prefix, the RAM
//! prompt cache, shared chunks after dropped history, checkpoints of sliding-window and recurrent
//! memory), and only the rest is processed, in chunks that a stop can interrupt.

use crate::ffi::llama_cpp;
use crate::native::core::{ContextReport, NativeLlama};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

/// Smallest shared chunk `--cache-reuse` moves instead of reprocessing (llama-server's preset value)
const CACHE_REUSE_MIN_CHUNK: usize = 256;

/// Prompt chunk of an idle-time job: a request that arrives waits for one chunk at most. Not smaller:
/// with layers in RAM every decode has a fixed cost (weights copied to the GPU, or a CPU pass under 32
/// tokens), so small chunks would multiply it without stopping sooner.
const BACKGROUND_PROMPT_CHUNK: usize = 64;

/// What prefill needs to know about the request and the context
pub(super) struct PrefillInput<'a> {
    /// The tokens the KV cache holds (the previous generation's result)
    pub cached: &'a [i32],
    pub prompt_tokens: &'a [i32],
    pub is_pivot: bool,
    pub n_ctx: usize,
    pub fit_reserve: usize,
    pub add_bos: bool,
    pub can_shift: bool,
    pub shifting: cluaiz_core::ContextShiftingMode,
    pub kv_reuse: Option<&'a str>,
    pub background: bool,
    pub cancel: Option<&'a AtomicBool>,
    /// The slot's KV sequence id
    pub seq_id: i32,
}

/// How prefill ended
pub(super) enum Prefilled {
    /// The KV holds these tokens; generation goes on from the last one
    Ready { tokens: Vec<i32>, n_cur: i32, started: std::time::Instant },
    /// A stop came between two prompt chunks: the KV keeps these tokens and nothing is generated
    Stopped(Vec<i32>),
}

/// Processes `tokens` from position `start_pos` in chunks (the last token gets logits); false when a
/// decode failed or the request was stopped (`stopped` is set)
///
/// # Safety
/// `llama` holds a loaded model and context; `batch` has room for `llama.n_batch` tokens.
pub(super) unsafe fn decode_from(
    llama: &NativeLlama,
    batch: &mut llama_cpp::LlamaBatch,
    tokens: &[i32],
    start_pos: usize,
    seq_id: i32,
    background: bool,
    cancel: Option<&AtomicBool>,
    stopped: &std::cell::Cell<bool>,
) -> bool {
    let cap = if background { BACKGROUND_PROMPT_CHUNK } else { usize::MAX };
    let mut start = 0;
    for len in llama.prompt_chunk_lens(tokens.len(), cap) {
        let chunk = &tokens[start..(start + len).min(tokens.len())];
        let chunk_start = start;
        start += chunk.len();
        if chunk.is_empty() {
            break;
        }
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            stopped.set(true);
            return false;
        }
        for (i, token) in chunk.iter().enumerate() {
            let index = chunk_start + i;
            *batch.token.add(i) = *token;
            *batch.pos.add(i) = (start_pos + index) as i32;
            *batch.n_seq_id.add(i) = 1;
            *(*batch.seq_id.add(i)).add(0) = seq_id;
            *batch.logits.add(i) = i8::from(index + 1 == tokens.len());
        }
        batch.n_tokens = chunk.len() as i32;
        let rc = llama_cpp::llama_decode(llama.ctx_ptr, *batch);
        if rc != 0 {
            tracing::warn!("⚠️ [Llama-Lib] Prefill chunk decode failed with code {} at position {}", rc, start_pos + chunk_start);
            return false;
        }
        // MTP: the drafter sees every target decode, prompt chunks included (llama-server); it follows
        // the first slot only
        if let Some(mtp) = llama.mtp.as_ref().filter(|_| seq_id == crate::native::context::FIRST_SLOT) {
            let pos0 = (start_pos + chunk_start) as i32;
            mtp.seq_rm(pos0);
            if !mtp.process_run(chunk, pos0, chunk_start + chunk.len() == tokens.len()) {
                tracing::warn!("🔮 [MTP] The drafter could not read prompt chunk at {pos0}; its guesses may be worse");
            }
        }
    }
    true
}

/// The newest checkpoint at or before `n_past` that loads, as the number of tokens it covers (0: none)
unsafe fn restart_at_checkpoint(llama: &NativeLlama, seq: i32, n_past: usize) -> usize {
    let ctx = llama.ctx_ptr;
    llama
        .slots[seq as usize].checkpoints
        .iter()
        .rev()
        .find(|c| c.n_tokens > 0 && c.n_tokens as usize <= n_past)
        .filter(|c| crate::native::context::load_checkpoint(ctx, seq, c))
        .map_or(0, |c| c.n_tokens as usize)
}

/// A continuation: appended after what the context already holds; when it does not fit, the oldest
/// tokens after BOS are shifted out first (llama-server's context shift). Returns where it starts.
unsafe fn continuation_start(llama: &mut NativeLlama, cached: &mut Vec<i32>, input: &PrefillInput, report: &mut ContextReport) -> anyhow::Result<usize> {
    let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
    let n_ctx = input.n_ctx;
    let seq = input.seq_id;
    let mut start = (llama_cpp::llama_memory_seq_pos_max(mem, seq) + 1).max(0) as usize;
    if cached.len() != start {
        // The cache's tokens are unknown (an earlier generation failed): start from it alone
        llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
        cached.clear();
        start = 0;
    }
    let needed = (start + input.prompt_tokens.len() + input.fit_reserve).saturating_sub(n_ctx);
    let n_keep = usize::from(input.add_bos);
    if needed > 0 && input.can_shift {
        if let Some(discard) = cluaiz_core::shift_discard(input.shifting, n_ctx, start.saturating_sub(n_keep)) {
            let n_discard = discard.max(needed).min(start - n_keep - 1);
            crate::native::context::shift_context(llama.ctx_ptr, seq, start as i32, n_keep as i32, n_discard as i32);
            cached.drain(n_keep..n_keep + n_discard);
            start -= n_discard;
            // Positions moved: no checkpoint describes this KV any more
            llama.slots[seq as usize].checkpoints.clear();
            report.shifted_tokens += n_discard;
            report.truncated = true;
            info!("🌊 [Context] Shifted out {} tokens so the continuation fits {} tokens of context", n_discard, n_ctx);
        }
    }
    if start + input.prompt_tokens.len() >= n_ctx {
        anyhow::bail!(
            "request ({} tokens) exceeds the available context size ({} tokens), try increasing it",
            start + input.prompt_tokens.len(),
            n_ctx
        );
    }
    llama.slots[seq as usize].checkpoints.retain(|c| c.n_tokens as usize <= start);
    Ok(start)
}

/// RAM prompt cache (llama-server `--cache-ram`, `prompt_cache.rs`): before the context is overwritten
/// its state is kept, and an earlier prompt that shares more with this one is restored. Only for a plain
/// KV: a sliding-window or recurrent state and MTP's own draft context do not come back whole from one
/// sequence state.
unsafe fn swap_with_prompt_cache(llama: &mut NativeLlama, seq: i32, cached: &mut Vec<i32>, prompt_tokens: &[i32]) {
    let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
    let plain_kv = llama_cpp::llama_model_n_swa(llama.model_ptr) == 0
        && !llama_cpp::llama_model_is_recurrent(llama.model_ptr)
        && !llama_cpp::llama_model_is_hybrid(llama.model_ptr)
        && llama.mtp.is_none();
    if !(plain_kv && llama.prompt_cache.enabled()) {
        return;
    }
    let lcp = crate::native::prompt_cache::common_prefix(cached, prompt_tokens);
    // The context will lose its tail: keep it first, as llama-server keeps an idle slot
    if lcp < cached.len() && !cached.is_empty() {
        let ctx = llama.ctx_ptr;
        let size = llama_cpp::llama_state_seq_get_size_ext(ctx, seq, 0);
        if size > 0 {
            let mut data = vec![0_u8; size];
            if llama_cpp::llama_state_seq_get_data_ext(ctx, data.as_mut_ptr(), size, seq, 0) == size {
                llama.prompt_cache.put(cached.clone(), data);
            }
        }
    }
    // Chosen after keeping the context: keeping may drop the oldest entries
    let best = llama.prompt_cache.best(prompt_tokens, cached);
    if let Some(entry) = best.and_then(|i| llama.prompt_cache.take(i)) {
        llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
        let restored = llama_cpp::llama_state_seq_set_data_ext(llama.ctx_ptr, entry.data.as_ptr(), entry.data.len(), seq, 0) == entry.data.len();
        llama.slots[seq as usize].checkpoints.clear();
        if restored {
            info!(
                "🗂️ [PromptCache] Restored an earlier prompt: {} tokens shared, against {} with the last one ({:.1} MB state, {} kept)",
                crate::native::prompt_cache::common_prefix(&entry.tokens, prompt_tokens),
                lcp,
                entry.data.len() as f64 / (1024.0 * 1024.0),
                llama.prompt_cache.len()
            );
            *cached = entry.tokens;
        } else {
            // The KV is empty now: start from nothing
            llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
            cached.clear();
        }
    }
}

/// How much of a new prompt the KV already holds, after reusing what it can. Returns `n_past` and the
/// tokens shared with the cache from the start (before any reuse rule).
unsafe fn reuse(llama: &mut NativeLlama, cached: &mut Vec<i32>, input: &PrefillInput, report: &mut ContextReport) -> (usize, usize) {
    let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
    let prompt_tokens = input.prompt_tokens;
    let seq = input.seq_id;
    swap_with_prompt_cache(llama, seq, cached, prompt_tokens);
    // Reuse the KV cache: the common prefix, then (llama-server `--cache-reuse`) shared chunks after it,
    // such as the history left after old turns were dropped
    let mut n_past = cached.iter().zip(prompt_tokens).take_while(|(a, b)| a == b).count();
    let common_prefix = n_past;
    // Moving chunks keeps KV that was computed with the text before it, which is right only when that
    // text was history dropped to fit. After an edit such as unloading a tool, the text after it must
    // be computed again, or the removed text keeps its influence. So: chunks only when this request
    // dropped history or asked for `kv_reuse: "chunk"`, never with `kv_reuse: "prefix"`.
    let chunk_reuse = match input.kv_reuse {
        Some("chunk") => true,
        Some("prefix") => false,
        _ => report.dropped_messages > 0,
    };
    if chunk_reuse && input.can_shift && n_past < cached.len() && n_past < prompt_tokens.len() {
        let prefix = n_past;
        n_past = crate::native::context::reuse_cache_chunks(llama.ctx_ptr, seq, cached, prompt_tokens, n_past, CACHE_REUSE_MIN_CHUNK);
        report.kv_reuse = "chunk";
        report.reused_chunk_tokens = n_past - prefix;
    }
    // The sampler needs fresh logits of the last prompt token: at least one is processed
    n_past = n_past.min(prompt_tokens.len().saturating_sub(1));
    // A sliding-window cache holds only the latest positions; when the kept prefix needs ones it no
    // longer has, it restarts at the newest checkpoint inside the prefix, else the prompt is processed
    // again (llama-server's context checkpoints)
    if n_past > 0 {
        let n_swa = llama_cpp::llama_model_n_swa(llama.model_ptr).max(1);
        if llama_cpp::llama_memory_seq_pos_min(mem, seq) > (n_past as i32 - n_swa).max(0) {
            n_past = restart_at_checkpoint(llama, seq, n_past);
            if n_past > 0 {
                info!("🧠 [Context] Restarted from the checkpoint at {} tokens (sliding window or recurrent state)", n_past);
            }
        }
    }
    // Recurrent memory cannot drop a tail: it restarts at the newest checkpoint inside the prefix
    // (llama-server's context checkpoints), else it starts over
    if n_past > 0 && !llama_cpp::llama_memory_seq_rm(mem, seq, n_past as i32, -1) {
        n_past = restart_at_checkpoint(llama, seq, n_past);
        if n_past > 0 && llama_cpp::llama_memory_seq_rm(mem, seq, n_past as i32, -1) {
            info!("🧠 [Context] Restarted from the checkpoint at {} tokens (recurrent state)", n_past);
        } else {
            n_past = 0;
        }
    }
    if n_past == 0 {
        llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
    }
    llama.slots[seq as usize].checkpoints.retain(|c| c.n_tokens as usize <= n_past);
    cached.truncate(n_past);
    (n_past, common_prefix)
}

/// Brings the KV in line with a text prompt and processes what is new
///
/// # Safety
/// `llama` holds a loaded model and context; `batch` has room for `llama.n_batch` tokens.
pub(super) unsafe fn prefill_text(
    llama: &mut NativeLlama,
    batch: &mut llama_cpp::LlamaBatch,
    input: &PrefillInput,
    report: &mut ContextReport,
) -> anyhow::Result<Prefilled> {
    let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
    let seq = input.seq_id;
    let prompt_tokens = input.prompt_tokens;
    let mut cached = input.cached.to_vec();
    let cached_before = cached.len();
    let (n_past, common_prefix) = if input.is_pivot {
        (continuation_start(llama, &mut cached, input, report)?, 0)
    } else {
        reuse(llama, &mut cached, input, report)
    };
    report.cache_n = n_past;
    // Why the tokens after the cache are processed (for the context report)
    report.cause = if input.is_pivot {
        if report.shifted_tokens > 0 { "shift" } else { "append" }
    } else if report.dropped_messages > 0 {
        "history_drop"
    } else if cached_before == 0 {
        "cold"
    } else if n_past + 1 < common_prefix.min(prompt_tokens.len()) {
        report.edit_at = Some(common_prefix);
        "restart"
    } else if common_prefix >= cached_before {
        "append"
    } else {
        report.edit_at = Some(common_prefix);
        "edit"
    };
    let new_tokens = if input.is_pivot { prompt_tokens.to_vec() } else { prompt_tokens[n_past..].to_vec() };
    cached.extend_from_slice(&new_tokens);
    tracing::debug!("🔍 [KV-Debug] context {} tokens, {} from the cache, {} to process", cached.len(), n_past, new_tokens.len());

    // The request was stopped between two prompt chunks
    let stopped = std::cell::Cell::new(false);
    let decode = |llama: &NativeLlama, batch: &mut llama_cpp::LlamaBatch, tokens: &[i32], start: usize| {
        decode_from(llama, batch, tokens, start, seq, input.background, input.cancel, &stopped)
    };
    // Sliding-window and recurrent (or hybrid) models cannot roll their KV back: checkpoint a few
    // tokens before the prompt end, so the next turn can restart there when its history differs from
    // this one's generation prompt onwards (llama-server does the same)
    let swa = llama_cpp::llama_model_n_swa(llama.model_ptr) > 0
        || llama_cpp::llama_model_is_recurrent(llama.model_ptr)
        || llama_cpp::llama_model_is_hybrid(llama.model_ptr);
    let tail = llama.checkpoint_tail();
    let started = std::time::Instant::now();
    let (mut prefilled, mut done) = (true, 0);
    for before_end in [tail + crate::native::context::CHECKPOINT_EARLY, tail] {
        let split = new_tokens.len().saturating_sub(before_end);
        if !swa || split == 0 || !prefilled {
            continue;
        }
        prefilled = decode(llama, batch, &new_tokens[done..split], n_past + done);
        done = split;
        if prefilled {
            if let Some(checkpoint) = crate::native::context::take_checkpoint(llama.ctx_ptr, seq, (n_past + split) as i32) {
                crate::native::context::remember_checkpoint(&mut llama.slots[seq as usize].checkpoints, checkpoint);
            }
        }
    }
    prefilled = prefilled && decode(llama, batch, &new_tokens[done..], n_past + done);
    if stopped.get() {
        // Stopped for a request: the KV keeps the cached prefix, the rest of this prompt goes
        if llama_cpp::llama_memory_seq_rm(mem, seq, n_past as i32, -1) {
            cached.truncate(n_past);
            llama.slots[seq as usize].checkpoints.retain(|c| c.n_tokens as usize <= n_past);
        } else {
            llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
            llama.slots[seq as usize].checkpoints.clear();
            cached.clear();
        }
        return Ok(Prefilled::Stopped(cached));
    }
    if !prefilled {
        tracing::warn!("⚠️ [Llama-Lib] Delta prefill failed (KV cache mismatch). Falling back to full prefill from scratch...");
        llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
        llama.slots[seq as usize].checkpoints.clear();
        report.cache_n = 0;
        if !decode(llama, batch, &cached, 0) {
            return Err(anyhow::anyhow!("Fatal: Full prefill fallback failed"));
        }
    }
    let n_cur = cached.len() as i32;
    Ok(Prefilled::Ready { tokens: cached, n_cur, started })
}
