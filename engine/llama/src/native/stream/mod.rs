//! Token generation for one request on the loaded model. Each part has its own file: the request
//! (`request`), thinking (`thinking`), the chat template (`template`), fitting the history into the
//! context (`fit`), the prompt into the KV (`prefill`), the answer's grammar and sampler
//! (`constraints`), the loop (`decode`), a full context while answering (`context_shift`), MTP's guard
//! and numbers (`mtp_guard`), the text sent out (`output`); the per-answer state is one `Sequence`. A
//! request that shares the model with others steps through `step` (driven by `crate::native::batch`).

mod constraints;
mod context_shift;
pub(super) mod decode;
mod fit;
mod mtp_guard;
mod output;
pub(crate) mod prefill;
mod request;
mod sequence;
mod template;
mod thinking;
pub(crate) mod run;
mod step;
#[cfg(test)]
mod thinking_call_tests;

use crate::native::core::NativeLlama;
use crate::native::media::{MediaInput, Projector};
use cluaiz_models::types::StructuralDNA;

pub(crate) struct StreamOptions<'a> {
    pub media: Option<(&'a mut MediaInput, &'a mut Projector)>,
    pub skip_reasoning: Option<&'a std::sync::atomic::AtomicBool>,
    /// The request's stop flag, read between prompt chunks too (a token callback only runs once
    /// the prompt is processed)
    pub cancel: Option<&'a std::sync::atomic::AtomicBool>,
    /// The slot (KV sequence id) the request generates in, below `NativeLlama::n_slots`. Media
    /// requests and MTP use `context::FIRST_SLOT` only.
    pub seq_id: i32,
}

pub fn stream_tokens(
    llama: &mut NativeLlama,
    prompt: &str,
    max_tokens: usize,
    dna: &StructuralDNA,
    last_prefilled_tokens: &[i32],
    callback: Box<dyn FnMut(String) -> bool + Send + 'static>,
) -> anyhow::Result<Vec<i32>> {
    stream_tokens_with_media(llama, prompt, max_tokens, dna, last_prefilled_tokens, callback, StreamOptions { media: None, skip_reasoning: None, cancel: None, seq_id: crate::native::context::FIRST_SLOT })
}

/// Shared template/sampler loop; only prefill differs for typed media requests.
pub(crate) fn stream_tokens_with_media(
    llama: &mut NativeLlama,
    prompt: &str,
    max_tokens: usize,
    dna: &StructuralDNA,
    last_prefilled_tokens: &[i32],
    callback: Box<dyn FnMut(String) -> bool + Send + 'static>,
    options: StreamOptions<'_>,
) -> anyhow::Result<Vec<i32>> {
    run::run(llama, prompt, max_tokens, dna, last_prefilled_tokens, callback, options)
}
