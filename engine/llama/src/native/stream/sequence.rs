//! Everything one answer changes while it is generated: its tokens and position in the KV, the text
//! side, thinking, MTP guesses waiting for a check, the MTP guard and the context report. The model, the
//! context and the sampler chain are shared (`NativeLlama`, `Constraints`); keeping the per-answer state
//! in one struct is what lets several answers share one context later (one `Sequence` per sequence id).

use super::mtp_guard::Guard;
use super::output::{Output, Thinking};
use crate::native::core::ContextReport;

pub(super) struct Sequence {
    /// The prompt and every accepted token
    pub history: Vec<i32>,
    /// The next position in the KV
    pub n_cur: i32,
    /// Answer tokens generated (thinking not counted)
    pub n_gen: i32,
    /// Tokens accepted (thinking included)
    pub tokens_out: i32,
    pub report: ContextReport,
    pub think: Thinking,
    pub output: Output,
    /// Why thinking ended (budget, request, model, closed)
    pub ended_by: &'static str,
    /// Thinking still open at the model's end was closed for it (once per generation)
    pub closed_open_thinking: bool,
    /// MTP: guesses the target decoded in one batch and the index of the next one to compare
    pub check: Option<(Vec<i32>, usize)>,
    /// The logits row the next token is sampled from (-1: the last, no guesses pending)
    pub row: i32,
    pub guard: Guard,
    /// The grammar sees only what the model writes outside thinking (a strict template grammar: all)
    pub grammar_active: bool,
}

impl Sequence {
    pub fn new(history: Vec<i32>, n_cur: i32, report: ContextReport, output: Output) -> Self {
        Self {
            history,
            n_cur,
            n_gen: 0,
            tokens_out: 0,
            report,
            think: Thinking::default(),
            output,
            ended_by: "model",
            closed_open_thinking: false,
            check: None,
            row: -1,
            guard: Guard::default(),
            grammar_active: false,
        }
    }
}

/// Wakes or puts to sleep a grammar that sees only the answer (no-op without a grammar)
///
/// # Safety
/// `grammar` is null or a live grammar sampler of `vocab`'s model.
pub(super) unsafe fn set_grammar(grammar_active: &mut bool, grammar: *mut std::ffi::c_void, vocab: *const std::ffi::c_void, active: bool, replay: &str) {
    if !grammar.is_null() && active != *grammar_active {
        crate::ffi::chat::set_tool_grammar_active(grammar, vocab, active, replay);
        *grammar_active = active;
    }
}
