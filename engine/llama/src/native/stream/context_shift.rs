//! Context full while answering. An answer asked to be longer than the room left (max_tokens) continues
//! with llama-server's context shift (keep BOS, discard the oldest of the rest) when the mode and the
//! memory allow it. Without max_tokens it stops here like llama-server's default (finish_reason
//! "length"): an answer longer than the context would push out the question itself and could not be
//! sent back in the next turn.

use super::decode::Gen;
use super::sequence::Sequence;
use crate::native::speculative::MtpDrafter;

/// Keeps room for the next token; false when the answer has to stop (`seq.report.stop` is "limit")
///
/// # Safety
/// `ctx` is the live context the sequence generates in.
pub(super) unsafe fn keep_room(
    ctx: *mut std::ffi::c_void,
    checkpoints: &mut Vec<crate::native::context::Checkpoint>,
    seq: &mut Sequence,
    gen: &Gen,
    mtp: &mut Option<&MtpDrafter>,
) -> bool {
    let (n_ctx, n_cur) = (gen.n_ctx, seq.n_cur);
    if (n_cur as usize) + 1 < n_ctx {
        return true;
    }
    let n_keep = usize::from(gen.add_bos);
    let n_left = (n_cur as usize).saturating_sub(n_keep);
    let longer_answer_asked = gen.max_tokens < n_ctx;
    match cluaiz_core::shift_discard(gen.shifting, n_ctx, n_left).filter(|_| gen.can_shift && longer_answer_asked) {
        Some(n_discard) => {
            crate::native::context::shift_context(ctx, gen.seq_id, n_cur, n_keep as i32, n_discard as i32);
            checkpoints.clear();
            // The draft context's positions no longer match: no guesses for the rest
            if let Some(m) = mtp.take() {
                m.seq_rm(0);
            }
            seq.history.drain(n_keep..n_keep + n_discard);
            seq.n_cur -= n_discard as i32;
            seq.report.shifted_tokens += n_discard;
            seq.report.truncated = true;
            tracing::warn!("🌊 [Context] Context full ({} tokens): shifted out {} old tokens and continued ({:?})", n_ctx, n_discard, gen.shifting);
            true
        }
        None => {
            seq.report.truncated = true;
            seq.report.stop = "limit";
            tracing::warn!(
                "🛑 [NativeStream] Context window full (n_cur={}, n_ctx={}). Stopping ({}).",
                n_cur,
                n_ctx,
                if !gen.can_shift {
                    "this model's memory cannot shift"
                } else if !longer_answer_asked {
                    "no max_tokens beyond the context"
                } else {
                    "context shifting is Off"
                }
            );
            false
        }
    }
}
