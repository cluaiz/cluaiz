//! Context shifting before the request: the oldest whole turns go until the prompt and the answer's
//! room fit, counted with the model's own tokenizer. A continuation (pivot) only appends to the
//! conversation already in the context, so it is fitted by a shift during prefill instead.

use super::template::Renderer;
use crate::native::core::{ContextExceeded, ContextReport, NativeLlama};
use crate::native::tokenizer::tokenize;
use tracing::info;

/// Results of this request are shortened in batches. The client sends the whole history each turn and
/// the Engine shortens it again the same way, so batches keep the shortened part the same for several
/// turns: the next steps append to the cached prompt instead of each changing it again, which costs a
/// whole new prefill.
const SHORTEN_BATCH: usize = 4;

/// The room a prompt is fitted into
pub(super) struct Room {
    pub n_ctx: usize,
    /// Room kept free for the answer (twice that for a model that thinks first)
    pub fit_reserve: usize,
    /// The answer's own reserve
    pub gen_reserve: usize,
    pub shifting: cluaiz_core::ContextShiftingMode,
    pub can_shift: bool,
    pub add_special: bool,
}

/// The prompt of a text request, fitted: messages dropped or shortened until the prompt fits. Returns
/// the rendered prompt and its tokens; what was dropped goes into `report`.
///
/// # Safety
/// `vocab` is the loaded model's vocabulary.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn fit_prompt(
    llama: &NativeLlama,
    renderer: &Renderer,
    vocab: *const std::ffi::c_void,
    messages: &mut Vec<(String, String)>,
    mut formatted_prompt: String,
    room: &Room,
    is_pivot: bool,
    report: &mut ContextReport,
) -> anyhow::Result<(String, Vec<i32>)> {
    let Room { n_ctx, fit_reserve, gen_reserve, shifting, can_shift, add_special } = *room;
    let mut prompt_tokens = tokenize(vocab, &formatted_prompt, add_special, true)?;
    let mut shortened = 0usize;
    while !is_pivot {
        if prompt_tokens.len() + fit_reserve <= n_ctx {
            break;
        }
        let mut sizes = messages
            .iter()
            .map(|(role, content)| Ok((role.as_str(), tokenize(vocab, content, false, false)?.len())))
            .collect::<anyhow::Result<Vec<_>>>()?;
        // The template adds tokens around every message (role markers, separators); spread them over
        // the messages, or a long chat frees too little per message and drops nearly everything
        let content_tokens: usize = sizes.iter().map(|(_, n)| n).sum();
        let per_message = prompt_tokens.len().saturating_sub(content_tokens) / sizes.len().max(1);
        // By their own sizes: spread, the tool schemas would count as earlier turns that can go, and
        // the note that replaces a result would look long
        let earlier_result = cluaiz_core::oldest_earlier_result(&sizes);
        let step_result = cluaiz_core::shorten_a_step_result(messages);
        let keep = cluaiz_core::room_to_keep(&sizes, prompt_tokens.len(), n_ctx, fit_reserve, gen_reserve);
        for (_, n) in &mut sizes {
            *n += per_message;
        }
        let overflow = (prompt_tokens.len() + keep).saturating_sub(n_ctx);
        let batch_open = shortened % SHORTEN_BATCH != 0;
        let Some(target) =
            (overflow > 0 || batch_open).then(|| cluaiz_core::tokens_to_free(shifting, n_ctx, overflow.max(1), can_shift)).flatten()
        else {
            break;
        };
        if let Some(at) = earlier_result {
            report.dropped_tokens += sizes[at].1;
            report.truncated = true;
            messages[at].1 = cluaiz_core::EARLIER_RESULT_NOTE.to_string();
            formatted_prompt = renderer.render(llama, messages)?;
            prompt_tokens = tokenize(vocab, &formatted_prompt, add_special, true)?;
            continue;
        }
        let (mut n_drop, mut freed) = cluaiz_core::oldest_turns_to_drop(&sizes, target);
        let mut start = usize::from(messages[0].0.eq_ignore_ascii_case("system"));
        if n_drop == 0 {
            // Only the current request is left. What its tools returned is worth more than the extra
            // room for thinking: steps go only when the answer's own room is short.
            let short = (prompt_tokens.len() + gen_reserve).saturating_sub(n_ctx);
            // Results are shortened before whole steps go: the calls and the start of what they
            // returned stay, so the model sees what it has done and what it found
            if let Some((at, shorter)) = step_result.filter(|_| short > 0 || batch_open) {
                shortened += 1;
                info!(
                    "🌊 [Context] Shortened the result of step message {} ({} to {} characters); its call stays",
                    at,
                    messages[at].1.chars().count(),
                    shorter.chars().count()
                );
                report.truncated = true;
                messages[at].1 = shorter;
                formatted_prompt = renderer.render(llama, messages)?;
                prompt_tokens = tokenize(vocab, &formatted_prompt, add_special, true)?;
                continue;
            }
            (start, n_drop, freed) = cluaiz_core::oldest_steps_to_drop(&sizes, short);
            if short == 0 || n_drop == 0 {
                break;
            }
        }
        messages.drain(start..start + n_drop);
        report.dropped_messages += n_drop;
        report.dropped_tokens += freed;
        report.truncated = true;
        formatted_prompt = renderer.render(llama, messages)?;
        prompt_tokens = tokenize(vocab, &formatted_prompt, add_special, true)?;
    }
    if report.dropped_messages > 0 {
        info!(
            "🌊 [Context] Dropped the {} oldest messages ({} tokens) so the prompt ({} tokens) fits {} tokens of context ({:?})",
            report.dropped_messages, report.dropped_tokens, prompt_tokens.len(), n_ctx, shifting
        );
    }
    if !is_pivot && prompt_tokens.len() >= n_ctx {
        return Err(ContextExceeded(format!(
            "request ({} tokens) exceeds the available context size ({} tokens), try increasing it",
            prompt_tokens.len(),
            n_ctx
        ))
        .into());
    }
    Ok((formatted_prompt, prompt_tokens))
}
