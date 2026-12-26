//! Narrow C ABI for the pinned upstream reasoning sampler; no copied sampler logic.

use anyhow::{bail, Result};
use std::ffi::{c_char, c_void, CString};

unsafe extern "C" {
    fn cluaiz_reasoning_wrap(
        chain: *mut c_void,
        vocab: *const c_void,
        start: *const c_char,
        end: *const c_char,
        also_ends: *const *const c_char,
        n_also: usize,
        forced: *const c_char,
        budget: i32,
        inside: bool,
        reasoning: *mut *mut c_void,
    ) -> *mut c_void;
    fn cluaiz_reasoning_force(sampler: *mut c_void) -> bool;
    fn cluaiz_reasoning_close(sampler: *mut c_void);
    fn cluaiz_reasoning_is_open(sampler: *const c_void) -> bool;
    fn cluaiz_reasoning_is_forcing(sampler: *const c_void) -> bool;
}

/// The tags and text around a thinking block
pub(crate) struct ThinkTags<'a> {
    pub start: &'a str,
    pub end: &'a str,
    /// Other tags that end thinking (a tool call opened inside it)
    pub also_ends: &'a [String],
    /// What is written to close thinking early
    pub forced: &'a str,
}

/// Borrowed from the composed chain; the generation owner must free that chain last.
pub(crate) struct ReasoningHandle {
    gate: *mut c_void,
    /// The generation's grammar (null: none), asked before thinking is closed for the model
    grammar: *mut c_void,
    vocab: *const c_void,
    forced: String,
}

impl ReasoningHandle {
    /// # Safety
    /// The owning chain is live and exclusively used by this generation thread.
    /// `line_done` = the budget is spent and the thinking just finished a line: it is closed now,
    /// before the sampler's hard limit (budget + grace) would cut it mid-sentence.
    pub(crate) unsafe fn poll(&self, requested: bool, line_done: bool, ended_by: &mut &'static str) {
        // SAFETY: this method has the same chain lifetime as force/is_forcing.
        if requested && unsafe { self.force() } {
            *ended_by = "skip";
            tracing::info!("Native reasoning sampler accepted this request's skip signal");
        } else if line_done && *ended_by == "model" && unsafe { self.force() } {
            *ended_by = "budget";
            tracing::info!("🧠 [NativeStream] Thinking budget reached; closed at the end of a line");
        } else if *ended_by == "model" && unsafe { self.is_forcing() } {
            // Forcing that the generation started itself ("closed") keeps its own name
            *ended_by = "budget";
        }
    }

    /// # Safety
    /// All handles are live, exclusively used by this generation; `grammar` (null: none) lives as long as the
    /// returned handle. On success the
    /// returned chain owns the old chain; on failure the caller still owns it.
    pub(crate) unsafe fn wrap(
        chain: *mut c_void,
        vocab: *const c_void,
        grammar: *mut c_void,
        tags: ThinkTags,
        budget: usize,
        inside: bool,
    ) -> Result<(*mut c_void, Self)> {
        let (start, end, forced) = (
            CString::new(tags.start)?,
            CString::new(tags.end)?,
            CString::new(tags.forced)?,
        );
        let also = tags.also_ends.iter().map(|tag| CString::new(tag.as_str())).collect::<Result<Vec<_>, _>>()?;
        let also_ptrs: Vec<*const c_char> = also.iter().map(|tag| tag.as_ptr()).collect();
        let mut borrowed = std::ptr::null_mut();
        // SAFETY: caller retains native chain/vocab; C strings live for this call.
        let root = unsafe {
            cluaiz_reasoning_wrap(
                chain,
                vocab,
                start.as_ptr(),
                end.as_ptr(),
                also_ptrs.as_ptr(),
                also_ptrs.len(),
                forced.as_ptr(),
                i32::try_from(budget).unwrap_or(i32::MAX),
                inside,
                &mut borrowed,
            )
        };
        if root.is_null() {
            bail!("Native reasoning sampler initialization failed");
        }
        Ok((root, Self { gate: borrowed, grammar, vocab, forced: tags.forced.to_string() }))
    }

    /// Keeps the gate with the text, before each next token. The gate compares tokens, the stream compares text:
    /// a tag that ends inside a token (`>\n`) ends the thinking only for the stream, and a start tag in a call's
    /// arguments opens thinking only for the gate. A gate left open there would write the closing text into the
    /// answer or the call when its budget is spent.
    ///
    /// # Safety
    /// The owning composed chain must still be alive on this generation thread.
    pub(crate) unsafe fn follow(&self, thinking: bool) {
        if !thinking {
            // SAFETY: lifetime/thread exclusivity is required by the caller.
            unsafe { cluaiz_reasoning_close(self.gate) }
        }
    }

    /// Closes open thinking: the sampler writes the closing text from the next token on. false: no thinking
    /// is open, or the grammar does not take that text where it stands (inside a tool call, or after it)
    ///
    /// # Safety
    /// The owning composed chain and the grammar must still be alive on this generation thread.
    pub(crate) unsafe fn force(&self) -> bool {
        // SAFETY: lifetime/thread exclusivity is required by the caller.
        unsafe {
            cluaiz_reasoning_is_open(self.gate)
                && (self.grammar.is_null() || crate::ffi::sampler::takes(self.grammar, self.vocab, &self.forced))
                && cluaiz_reasoning_force(self.gate)
        }
    }

    /// # Safety
    /// The owning composed chain must still be alive on this generation thread.
    pub(crate) unsafe fn is_forcing(&self) -> bool {
        // SAFETY: lifetime/thread exclusivity is required by the caller.
        unsafe { cluaiz_reasoning_is_forcing(self.gate) }
    }
}
