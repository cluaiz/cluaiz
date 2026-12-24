//! A text prompt into the KV: what the context already holds is reused (the common prefix, the RAM
//! prompt cache, shared chunks after dropped history, checkpoints of sliding-window and recurrent
//! memory), and only the rest is processed, in chunks (`Reading`). A stop can interrupt it between two
//! chunks, and in shared steps the other slots go on between them (`crate::native::batch`).

use crate::ffi::llama_cpp;
use crate::native::core::{ContextReport, NativeLlama};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

/// Smallest shared chunk `--cache-reuse` moves instead of reprocessing (llama-server's preset value)
const CACHE_REUSE_MIN_CHUNK: usize = 256;

/// Prompt chunk of an idle-time job: a request that arrives waits for one chunk at most. Not smaller:
/// with layers in RAM every decode has a fixed cost (weights copied to the GPU, or a CPU pass under 32
/// tokens), so small chunks would multiply it without stopping sooner.
pub(super) const BACKGROUND_PROMPT_CHUNK: usize = 64;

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
    /// The slot's KV sequence id
    pub seq_id: i32,
}

/// Where a prompt stands after one chunk
#[derive(Debug, PartialEq)]
pub(crate) enum Read {
    /// More chunks to process
    More,
    /// The KV holds the whole prompt, and the last decode gave the logits of its last token
    Ready,
    /// A stop came before this chunk: the KV keeps the tokens that were in it before (`Reading::tokens`)
    Stopped,
}

/// A prompt on its way into the KV
pub(super) struct Reading {
    /// What the KV holds when all is processed: the reused tokens, then the new ones
    pub tokens: Vec<i32>,
    /// Tokens the KV held at the start
    reused: usize,
    /// Tokens the KV holds now
    done: usize,
    /// Where checkpoints are taken, in order; those behind `done` are taken
    cuts: Vec<usize>,
    seq_id: i32,
    /// The one attempt to process everything from nothing is used up
    from_nothing: bool,
    pub started: std::time::Instant,
}

impl Reading {
    pub(super) fn left(&self) -> usize {
        self.tokens.len() - self.done
    }

    /// The end of the part `done` is in: the next checkpoint, or the end of the prompt
    fn part_end(&self) -> usize {
        self.cuts.iter().copied().find(|cut| *cut > self.done).unwrap_or(self.tokens.len())
    }

    /// Processes the next chunk, `cap` tokens at most. With the same `cap` each time the chunks are those
    /// of `prompt_chunk_lens` for the part
    ///
    /// # Safety
    /// `llama` holds a loaded model and context, the same since `begin_text`, and nobody else changed the
    /// sequence; `batch` has room for `llama.n_batch` tokens.
    pub(super) unsafe fn next(
        &mut self,
        llama: &mut NativeLlama,
        batch: &mut llama_cpp::LlamaBatch,
        cap: usize,
        cancel: Option<&AtomicBool>,
        report: &mut ContextReport,
    ) -> anyhow::Result<Read> {
        let mem = llama_cpp::llama_get_memory(llama.ctx_ptr);
        let seq = self.seq_id;
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            // Stopped for a request: the KV keeps the cached prefix, the rest of this prompt goes
            let kept = self.reused;
            if llama_cpp::llama_memory_seq_rm(mem, seq, kept as i32, -1) {
                self.tokens.truncate(kept);
                llama.slots[seq as usize].checkpoints.retain(|c| c.n_tokens as usize <= kept);
            } else {
                llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
                llama.slots[seq as usize].checkpoints.clear();
                self.tokens.clear();
            }
            return Ok(Read::Stopped);
        }
        if self.done == self.tokens.len() {
            return Ok(Read::Ready);
        }
        let end = self.part_end();
        let len = llama.prompt_chunk_lens(end - self.done, cap)[0].min(end - self.done);
        if !decode_chunk(llama, batch, &self.tokens[self.done..self.done + len], self.done, seq, self.done + len == end) {
            if self.from_nothing {
                return Err(anyhow::anyhow!("Fatal: Full prefill fallback failed"));
            }
            tracing::warn!("⚠️ [Llama-Lib] Delta prefill failed (KV cache mismatch). Falling back to full prefill from scratch...");
            llama_cpp::llama_memory_seq_rm(mem, seq, -1, -1);
            llama.slots[seq as usize].checkpoints.clear();
            report.cache_n = 0;
            (self.from_nothing, self.reused, self.done) = (true, 0, 0);
            self.cuts.clear();
            return Ok(Read::More);
        }
        self.done += len;
        if self.cuts.contains(&self.done) {
            if let Some(checkpoint) = crate::native::context::take_checkpoint(llama.ctx_ptr, seq, self.done as i32) {
                crate::native::context::remember_checkpoint(&mut llama.slots[seq as usize].checkpoints, checkpoint);
            }
        }
        Ok(if self.done == self.tokens.len() { Read::Ready } else { Read::More })
    }
}

/// Processes one chunk from position `start`; `last`: its last token gets logits. false: the decode failed
unsafe fn decode_chunk(llama: &NativeLlama, batch: &mut llama_cpp::LlamaBatch, chunk: &[i32], start: usize, seq_id: i32, last: bool) -> bool {
    for (i, token) in chunk.iter().enumerate() {
        *batch.token.add(i) = *token;
        *batch.pos.add(i) = (start + i) as i32;
        *batch.n_seq_id.add(i) = 1;
        *(*batch.seq_id.add(i)).add(0) = seq_id;
        *batch.logits.add(i) = i8::from(last && i + 1 == chunk.len());
    }
    batch.n_tokens = chunk.len() as i32;
    let rc = llama_cpp::llama_decode(llama.ctx_ptr, *batch);
    if rc != 0 {
        tracing::warn!("⚠️ [Llama-Lib] Prefill chunk decode failed with code {} at position {}", rc, start);
        return false;
    }
    // MTP: the drafter sees every target decode, prompt chunks included (llama-server); it follows
    // the first slot only
    if let Some(mtp) = llama.mtp.as_ref().filter(|_| seq_id == crate::native::context::FIRST_SLOT) {
        mtp.seq_rm(start as i32);
        if !mtp.process_run(chunk, start as i32, last) {
            tracing::warn!("🔮 [MTP] The drafter could not read prompt chunk at {start}; its guesses may be worse");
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

/// Brings the KV in line with a text prompt; `Reading::next` processes what is new
///
/// # Safety
/// `llama` holds a loaded model and context.
pub(super) unsafe fn begin_text(llama: &mut NativeLlama, input: &PrefillInput, report: &mut ContextReport) -> anyhow::Result<Reading> {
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
    cached.extend_from_slice(if input.is_pivot { prompt_tokens } else { &prompt_tokens[n_past..] });
    tracing::debug!("🔍 [KV-Debug] context {} tokens, {} from the cache, {} to process", cached.len(), n_past, cached.len() - n_past);
    // Sliding-window and recurrent (or hybrid) models cannot roll their KV back: checkpoint a few
    // tokens before the prompt end, so the next turn can restart there when its history differs from
    // this one's generation prompt onwards (llama-server does the same)
    let swa = llama_cpp::llama_model_n_swa(llama.model_ptr) > 0
        || llama_cpp::llama_model_is_recurrent(llama.model_ptr)
        || llama_cpp::llama_model_is_hybrid(llama.model_ptr);
    let tail = llama.checkpoint_tail();
    Ok(Reading {
        cuts: if swa { checkpoints_at(n_past, cached.len(), tail) } else { Vec::new() },
        tokens: cached,
        reused: n_past,
        done: n_past,
        seq_id: seq,
        from_nothing: false,
        started: std::time::Instant::now(),
    })
}

/// Where a prompt that is processed from `from` to `end` gets its checkpoints
fn checkpoints_at(from: usize, end: usize, tail: usize) -> Vec<usize> {
    [tail + crate::native::context::CHECKPOINT_EARLY, tail].iter().filter_map(|before| end.checked_sub(*before)).filter(|cut| *cut > from).collect()
}

#[cfg(test)]
mod tests {
    use super::checkpoints_at;

    #[test]
    fn checkpoints_stand_before_the_end_and_after_the_reused_part() {
        assert_eq!(checkpoints_at(0, 1000, 4), vec![932, 996]);
        assert_eq!(checkpoints_at(950, 1000, 4), vec![996], "the early one is in the reused part");
        assert!(checkpoints_at(996, 1000, 4).is_empty() && checkpoints_at(0, 3, 4).is_empty());
    }
}
