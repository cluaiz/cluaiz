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
}

impl Slot {
    /// One slot per KV sequence of a context with `n_slots` sequences
    pub fn all(n_slots: u32) -> Vec<Slot> {
        (0..n_slots.max(1) as i32).map(|id| Slot { id, ..Default::default() }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Slot;

    #[test]
    fn one_slot_per_sequence_id() {
        let slots = Slot::all(3);
        assert_eq!(slots.iter().map(|s| s.id).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(Slot::all(0).len(), 1);
    }
}
