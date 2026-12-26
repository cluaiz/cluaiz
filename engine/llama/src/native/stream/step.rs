//! One request's part of a shared step (`crate::native::batch`): the answer's first token after its
//! prompt, keeping a sampled token (the same checks and text rules as `decode::generate`), and the next
//! token from its row of the step's decode. MTP does not run here: its drafter follows one sequence
//! (`batch` never drafts).

use super::decode::{before_token, first_token, keep_token, next_token};
use super::run::Active;
use crate::native::core::NativeLlama;
use std::sync::atomic::AtomicBool;

impl Active {
    /// The first token, sampled right after the prompt's decode (before any other decode overwrites its
    /// logits)
    ///
    /// # Safety
    /// The last decode on `llama`'s context was this request's last prompt chunk.
    pub(crate) unsafe fn first(&mut self, llama: &NativeLlama, skip: Option<&AtomicBool>) -> anyhow::Result<i32> {
        let gen = self.gen(skip, None);
        let (seq, cons, _, reasoning) = self.parts();
        first_token(llama.ctx_ptr, seq, &gen, cons, reasoning)
    }

    /// Keeps `token` and returns the token to decode for this request, or None when the answer ended
    /// (`seq.report.stop` says why). Err: the samplers failed and the request ends with that error
    ///
    /// # Safety
    /// The logits of this request's row are still those of the last decode.
    pub(crate) unsafe fn advance(
        &mut self,
        llama: &mut NativeLlama,
        mut token: i32,
        skip: Option<&AtomicBool>,
        cancel: Option<&AtomicBool>,
        callback: &mut dyn FnMut(String) -> bool,
    ) -> anyhow::Result<Option<i32>> {
        let gen = self.gen(skip, cancel);
        let slot = self.seq_id as usize;
        let (seq, cons, rules, reasoning) = self.parts();
        if !before_token(llama, seq, &gen, cons, &rules, reasoning, &mut token)? {
            return Ok(None);
        }
        if !keep_token(llama.ctx_ptr, &mut llama.slots[slot].checkpoints, seq, &gen, cons, &rules, token, &mut None, callback) {
            return Ok(None);
        }
        Ok(Some(token))
    }

    /// The token went into the step's batch at `row` and was decoded: it is in the KV now
    pub(crate) fn decoded(&mut self, row: i32) {
        self.seq.n_cur += 1;
        self.seq.row = row;
    }

    /// The next token, from this request's row of the step's decode
    ///
    /// # Safety
    /// The last decode on `llama`'s context held this request's token at `seq.row`.
    pub(crate) unsafe fn next(&mut self, llama: &NativeLlama, skip: Option<&AtomicBool>) -> anyhow::Result<i32> {
        let gen = self.gen(skip, None);
        let (seq, cons, _, reasoning) = self.parts();
        next_token(llama.ctx_ptr, seq, &gen, cons, reasoning)
    }

    /// The next position in this request's KV sequence
    pub(crate) fn n_cur(&self) -> i32 {
        self.seq.n_cur
    }

    /// Ends the answer for `reason` (a failed step decode: "error")
    pub(crate) fn stop_with(&mut self, reason: &'static str) {
        self.seq.report.stop = reason;
    }

    /// Tokens generated so far (thinking included)
    pub(crate) fn tokens_out(&self) -> i32 {
        self.seq.tokens_out
    }

    /// The prompt tokens processed (not taken from the cache)
    pub(crate) fn processed_tokens(&self) -> usize {
        self.seq.report.processed_tokens
    }
}
