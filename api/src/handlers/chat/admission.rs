//! Who generates next on the loaded model. The model answers as many chat turns at once as it has
//! slots (`serving.slots`, default 1: one turn at a time; with more, the turns share the model's steps,
//! `engine/runtime/src/batch_host.rs`); turns that arrive meanwhile wait in a queue per organisation, and the next turn is taken from the
//! organisations in turn (round robin), first come first served inside one. So one organisation
//! with many requests does not hold back another's single request for longer than one turn.
//!
//! A turn that cannot wait (the queue is full: `serving.max_queued`, or its organisation's part of it:
//! `serving.per_org_max_queued`) or that waited `serving.queue_timeout_seconds` gets HTTP 429 with
//! `code: "busy"` and a Retry-After header, never an endless wait. A provider's model is not queued:
//! it does not use the local model.
//!
//! Turns of one model share it; a turn for another model waits until every running turn has ended,
//! and turns that arrive after it wait behind it. So a model switch never unloads a model a turn
//! is still using (run 118: the switched-to model was unloaded 104 ms after its load by the next
//! turn of the old model, and its own turn failed with "No model loaded in EngineHost").

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// The admission queue of one loaded model
#[derive(Default)]
pub struct Admission {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Turns that hold a slot now
    running: usize,
    /// The model of the running turns (kept after they end, until a turn of another model starts)
    model: String,
    /// Turns that may run at once, from the latest `enter`
    capacity: usize,
    /// Organisation → waiting turns (id, model), oldest first
    waiting: HashMap<String, VecDeque<(u64, String, oneshot::Sender<()>)>>,
    /// Organisations in the order they are served next
    order: VecDeque<String>,
    /// The organisation whose turn runs now: an organisation that starts waiting goes ahead of it
    running_org: Option<String>,
    next_id: u64,
}

impl State {
    fn queued(&self) -> usize {
        self.waiting.values().map(VecDeque::len).sum()
    }

    /// Starts waiting turns while slots are free, organisations in turn. A turn for another model
    /// starts only when none runs, and the turns behind it wait for it.
    fn pass_on(&mut self) {
        while self.running < self.capacity.max(1) {
            let Some(org) = self.order.front().cloned() else { return };
            let Some(queue) = self.waiting.get_mut(&org) else {
                self.order.pop_front();
                continue;
            };
            let Some((_, model, _)) = queue.front() else {
                self.waiting.remove(&org);
                self.order.pop_front();
                continue;
            };
            if self.running > 0 && *model != self.model {
                return;
            }
            let (_, model, tx) = queue.pop_front().expect("front checked above");
            let empty = queue.is_empty();
            self.order.pop_front();
            if empty {
                self.waiting.remove(&org);
            } else {
                self.order.push_back(org.clone());
            }
            if tx.send(()).is_ok() {
                self.running += 1;
                self.model = model;
                self.running_org = Some(org);
            }
        }
    }
}

/// The model belongs to this turn until it is dropped
pub struct Turn {
    admission: &'static Admission,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.admission.state.lock().unwrap_or_else(|e| e.into_inner());
        state.running = state.running.saturating_sub(1);
        if state.running == 0 {
            state.running_org = None;
        }
        // The slot goes to the next waiting turn, if it may start now
        state.pass_on();
    }
}

/// Why a turn did not get the model
#[derive(Debug, PartialEq)]
pub enum Busy {
    /// The queue (or the organisation's part of it) is full
    Full,
    /// It waited the whole queue timeout
    Waited,
}

/// The limits a turn waits under
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_queued: usize,
    pub per_org_max_queued: usize,
    pub timeout: Duration,
    /// Turns that may run at once (the slots)
    pub capacity: usize,
}

impl From<&cluaiz_core::ServingSettings> for Limits {
    fn from(s: &cluaiz_core::ServingSettings) -> Self {
        Self {
            max_queued: s.max_queued,
            per_org_max_queued: s.per_org_max_queued,
            timeout: Duration::from_secs(s.queue_timeout_seconds),
            capacity: s.slots.max(1) as usize,
        }
    }
}

impl Admission {
    /// Waits for `model` on behalf of `org`
    pub async fn enter(&'static self, org: &str, model: &str, limits: Limits) -> Result<Turn, Busy> {
        let (id, rx) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.capacity = limits.capacity.max(1);
            if state.running < state.capacity && state.queued() == 0 && (state.running == 0 || state.model == model) {
                state.running += 1;
                state.model = model.to_string();
                state.running_org = Some(org.to_string());
                return Ok(Turn { admission: self });
            }
            let org_queued = state.waiting.get(org).map_or(0, VecDeque::len);
            if state.queued() >= limits.max_queued || (limits.per_org_max_queued > 0 && org_queued >= limits.per_org_max_queued) {
                return Err(Busy::Full);
            }
            let (tx, rx) = oneshot::channel();
            state.next_id += 1;
            let id = state.next_id;
            if org_queued == 0 {
                // Ahead of the organisation that holds the model now, so one organisation's many turns
                // never keep another's first turn waiting longer than the running one
                let running = state.running_org.clone();
                match state.order.iter().position(|o| Some(o) == running.as_ref()) {
                    Some(at) if running.as_deref() != Some(org) => state.order.insert(at, org.to_string()),
                    _ => state.order.push_back(org.to_string()),
                }
            }
            state.waiting.entry(org.to_string()).or_default().push_back((id, model.to_string(), tx));
            (id, rx)
        };
        match tokio::time::timeout(limits.timeout, rx).await {
            Ok(Ok(())) => Ok(Turn { admission: self }),
            _ => {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(queue) = state.waiting.get_mut(org) {
                    queue.retain(|(waiting, _, _)| *waiting != id);
                    if queue.is_empty() {
                        state.waiting.remove(org);
                        state.order.retain(|o| o != org);
                    }
                }
                // A turn of another model that waited at the head may have kept others back
                state.pass_on();
                Err(Busy::Waited)
            }
        }
    }

    /// Turns waiting now
    pub fn queued(&self) -> usize {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).queued()
    }
}

/// The chat model's admission queue
pub static CHAT: LazyLock<Admission> = LazyLock::new(Admission::default);

/// Chat turns admitted and turned away as `busy` since the Engine started (`/metrics`)
pub static ADMITTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static BUSY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn limits(max: usize, per_org: usize, ms: u64) -> Limits {
        Limits { max_queued: max, per_org_max_queued: per_org, timeout: Duration::from_millis(ms), capacity: 1 }
    }

    fn leak() -> &'static Admission {
        Box::leak(Box::new(Admission::default()))
    }

    #[tokio::test]
    async fn another_org_goes_next_even_behind_many_turns() {
        let a = leak();
        let first = a.enter("org_a", "m", limits(100, 0, 5_000)).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for i in 0..5 {
            let order = order.clone();
            tasks.push(tokio::spawn(async move {
                let turn = a.enter("org_a", "m", limits(100, 0, 5_000)).await.unwrap();
                order.lock().unwrap().push(format!("a{i}"));
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(turn);
            }));
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let o = order.clone();
        tasks.push(tokio::spawn(async move {
            let turn = a.enter("org_b", "m", limits(100, 0, 5_000)).await.unwrap();
            o.lock().unwrap().push("b".into());
            drop(turn);
        }));
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(a.queued(), 6);
        drop(first);
        for t in tasks {
            t.await.unwrap();
        }
        let order = order.lock().unwrap().clone();
        assert_eq!(order[0], "b", "b goes right after the running turn of org_a: {order:?}");
        // The same once org_a's turns have started: a new organisation goes next
        let held = a.enter("org_a", "m", limits(100, 0, 5_000)).await.unwrap();
        let o2 = Arc::new(Mutex::new(Vec::new()));
        let mut t2 = Vec::new();
        for i in 0..3 {
            let o2 = o2.clone();
            t2.push(tokio::spawn(async move {
                let turn = a.enter("org_a", "m", limits(100, 0, 5_000)).await.unwrap();
                o2.lock().unwrap().push(format!("a{i}"));
                tokio::time::sleep(Duration::from_millis(20)).await;
                drop(turn);
            }));
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        drop(held);
        tokio::time::sleep(Duration::from_millis(5)).await; // a0 runs now
        let o = o2.clone();
        t2.push(tokio::spawn(async move {
            let turn = a.enter("org_c", "m", limits(100, 0, 5_000)).await.unwrap();
            o.lock().unwrap().push("c".into());
            drop(turn);
        }));
        for t in t2 {
            t.await.unwrap();
        }
        assert_eq!(o2.lock().unwrap()[..2], ["a0".to_string(), "c".to_string()], "{:?}", o2.lock().unwrap());
        assert_eq!(order.len(), 6);
    }

    #[tokio::test]
    async fn a_full_queue_and_a_long_wait_are_busy() {
        let a = leak();
        let held = a.enter("o", "m", limits(1, 0, 1_000)).await.unwrap();
        let waiting = tokio::spawn(async move { a.enter("o", "m", limits(1, 0, 1_000)).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(a.enter("o", "m", limits(1, 0, 1_000)).await.err(), Some(Busy::Full));
        assert_eq!(a.enter("p", "m", limits(10, 1, 50)).await.err(), Some(Busy::Waited));
        drop(held);
        assert!(waiting.await.unwrap().is_ok());
        // The model is free again after the waiting turn ended
        assert!(a.enter("o", "m", limits(1, 0, 50)).await.is_ok());
    }

    #[tokio::test]
    async fn an_org_limit_leaves_room_for_others() {
        let a = leak();
        let _held = a.enter("x", "m", limits(10, 1, 2_000)).await.unwrap();
        let _w = tokio::spawn(async move { a.enter("x", "m", limits(10, 1, 2_000)).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(a.enter("x", "m", limits(10, 1, 50)).await.err(), Some(Busy::Full));
        assert_eq!(a.enter("y", "m", limits(10, 1, 50)).await.err(), Some(Busy::Waited), "y may queue (and here times out)");
    }

    #[tokio::test]
    async fn as_many_turns_run_as_the_model_has_slots() {
        let a = leak();
        let two = Limits { capacity: 2, ..limits(10, 0, 50) };
        let first = a.enter("org_a", "m", two).await.unwrap();
        let _second = a.enter("org_b", "m", two).await.unwrap();
        // The third waits for a slot and gets it when one ends
        let waiting = tokio::spawn(async move { a.enter("org_c", "m", Limits { capacity: 2, ..limits(10, 0, 5_000) }).await.is_ok() });
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(a.queued(), 1);
        drop(first);
        assert!(waiting.await.unwrap());
        assert_eq!(a.queued(), 0);
    }

    #[tokio::test]
    async fn a_turn_for_another_model_waits_for_the_running_turns_and_the_rest_wait_behind_it() {
        let a = leak();
        let four = Limits { capacity: 4, ..limits(10, 0, 5_000) };
        let old = a.enter("o", "small", four).await.unwrap();
        let order: Arc<Mutex<Vec<(&'static str, bool)>>> = Arc::new(Mutex::new(Vec::new()));
        // (model, start or end) in the order they happen
        let turn_of = |org: &'static str, model: &'static str, order: Arc<Mutex<Vec<(&'static str, bool)>>>| {
            tokio::spawn(async move {
                let turn = a.enter(org, model, four).await.unwrap();
                order.lock().unwrap().push((model, true));
                tokio::time::sleep(Duration::from_millis(20)).await;
                order.lock().unwrap().push((model, false));
                drop(turn);
            })
        };
        let switch = turn_of("o", "big", order.clone());
        tokio::time::sleep(Duration::from_millis(10)).await;
        let later = turn_of("p", "small", order.clone());
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(order.lock().unwrap().is_empty(), "a free slot does not start a turn of another model");
        drop(old);
        switch.await.unwrap();
        later.await.unwrap();
        // Both ran, one model at a time: every start follows the other model's end
        let events = order.lock().unwrap().clone();
        assert_eq!(events.len(), 4, "{events:?}");
        assert_eq!(events[0].0, events[1].0, "{events:?}");
        assert!(!events[1].1 && events[2].1 && events[2].0 != events[0].0, "{events:?}");
    }

    #[tokio::test]
    async fn turns_of_the_same_model_share_the_slots() {
        let a = leak();
        let two = Limits { capacity: 2, ..limits(10, 0, 200) };
        let _x = a.enter("o", "m", two).await.unwrap();
        assert!(a.enter("p", "m", two).await.is_ok());
    }
}
