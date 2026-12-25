//! What one slot remembers between and after its requests: the slot's own sliding-window checkpoints and
//! the reports of its last answer (context rules, thinking, MTP timings). The model, the context and the
//! KV memory are shared by all slots (`NativeLlama`); each slot owns one KV sequence (its `id`), as each
//! llama-server slot owns one `seq_id` (tools/server/server-context.cpp `server_slot`). With
//! `serving.slots` 1 there is one slot and these are the fields `NativeLlama` held before slots existed.

use crate::native::context::Checkpoint;
use crate::native::core::{ContextReport, GenerationTimings, ThinkingReport};

#[derive(Default)]
pub struct Slot {
    /// The KV sequence id of this slot
    pub id: i32,
    /// Sliding-window checkpoints of this slot's sequence (llama-server context checkpoints), oldest first
    pub checkpoints: Vec<Checkpoint>,
    /// What the context rules did in this slot's last generation
    pub last_context: Option<ContextReport>,
    /// Thinking budget and use of this slot's last generation (None when the model did not think)
    pub last_thinking: Option<ThinkingReport>,
    /// Timings of this slot's last generation when MTP drafted in it (see `NativeLlama::timings`)
    pub mtp_timings: Option<GenerationTimings>,
    /// The tokens this slot's KV sequence holds after its last shared-step request (`batch`); its next
    /// request reuses their common prefix. A request alone on the model keeps its own list (the host's).
    pub tokens: Vec<i32>,
    /// The raw request text of that request, to give a follow-up the slot that holds its prefix
    pub prompt: String,
    /// Which request of the scheduler took it last, counted from 1. 0: none yet
    pub used: u64,
}

impl Slot {
    /// One slot per KV sequence of a context with `n_slots` sequences
    pub fn all(n_slots: u32) -> Vec<Slot> {
        (0..n_slots.max(1) as i32).map(|id| Slot { id, ..Default::default() }).collect()
    }
}

/// A slot is worth keeping for a request when a tenth of the request stands in it already (llama-server
/// `slot_prompt_similarity`, 0.1)
const ALIKE: usize = 10;
/// Bytes that count as nothing in common: every request of a model begins with the same few template marks, and
/// in a very short one they are more than a tenth
const MARKS: usize = 32;

/// The free slot for `prompt`: the one whose last request shares the longest start with it, so that its KV
/// prefix is reused. When no slot shares enough, the one that was not used for the longest time: a short
/// request beside a long chat then leaves the KV of the chat alone
pub fn choose<'a>(free: impl Iterator<Item = &'a Slot>, prompt: &str) -> Option<i32> {
    let shared = |s: &Slot| s.prompt.bytes().zip(prompt.bytes()).take_while(|(a, b)| a == b).count();
    let alike = |s: &Slot| Some(shared(s)).filter(|n| *n > MARKS && n * ALIKE >= prompt.len()).unwrap_or(0);
    free.max_by_key(|s| (alike(s), std::cmp::Reverse((s.used, s.id)))).map(|s| s.id)
}

#[cfg(test)]
mod tests {
    use super::{choose, Slot};

    #[test]
    fn one_slot_per_sequence_id() {
        let slots = Slot::all(3);
        assert_eq!(slots.iter().map(|s| s.id).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(Slot::all(0).len(), 1);
    }

    #[test]
    fn a_strange_request_leaves_the_slot_of_a_chat_alone() {
        let mut slots = Slot::all(3);
        let mut used = 0;
        let mut take = |prompt: &str, busy: &[i32]| {
            let id = choose(slots.iter().filter(|s| !busy.contains(&s.id)), prompt)?;
            used += 1;
            (slots[id as usize].prompt, slots[id as usize].used) = (prompt.to_owned(), used);
            Some(id)
        };
        let talk = format!("<|im_start|>system\n{}", "Talk. ".repeat(500));
        let check = |n: u32| format!("<|im_start|>user\n{}{n}", "Decide. ".repeat(100));
        assert_eq!(take(&talk, &[]), Some(0));
        assert_eq!(take(&check(1), &[]), Some(1), "both begin with a template mark only");
        assert_eq!(take(&format!("{talk}more"), &[]), Some(0), "the chat finds its KV again");
        assert_eq!(take(&check(2), &[]), Some(1), "and so does the next check");
        assert_eq!(take("<|im_start|>a job", &[0]), Some(2), "a slot nobody used comes first");
        assert_eq!(take("<|im_start|>another", &[]), Some(0), "then the one that rested longest");
        assert_eq!(take("x", &[0, 1, 2]), None);
    }
}
