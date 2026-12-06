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
    /// Organisation → waiting turns, oldest first
    waiting: HashMap<String, VecDeque<(u64, oneshot::Sender<()>)>>,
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

    /// Hands the model to the next waiting turn, organisations in turn; false when none waits
    fn pass_on(&mut self) -> bool {
        while let Some(org) = self.order.pop_front() {
            let Some(queue) = self.waiting.get_mut(&org) else { continue };
            while let Some((_, tx)) = queue.pop_front() {
                if tx.send(()).is_ok() {
                    self.running_org = Some(org.clone());
                    if queue.is_empty() {
                        self.waiting.remove(&org);
                    } else {
                        self.order.push_back(org);
                    }
                    return true;
                }
            }
            self.waiting.remove(&org);
        }
        false
    }
}

/// The model belongs to this turn until it is dropped
pub struct Turn {
    admission: &'static Admission,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.admission.state.lock().unwrap_or_else(|e| e.into_inner());
        // The slot goes to the next waiting turn, else it is free
        if !state.pass_on() {
            state.running = state.running.saturating_sub(1);
            if state.running == 0 {
                state.running_org = None;
            }
        }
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
    /// Waits for the model on behalf of `org`
    pub async fn enter(&'static self, org: &str, limits: Limits) -> Result<Turn, Busy> {
        let (id, rx) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.running < limits.capacity.max(1) && state.queued() == 0 {
                state.running += 1;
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
            state.waiting.entry(org.to_string()).or_default().push_back((id, tx));
            (id, rx)
        };
        match tokio::time::timeout(limits.timeout, rx).await {
            Ok(Ok(())) => Ok(Turn { admission: self }),
            _ => {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(queue) = state.waiting.get_mut(org) {
                    queue.retain(|(waiting, _)| *waiting != id);
                    if queue.is_empty() {
                        state.waiting.remove(org);
                        state.order.retain(|o| o != org);
                    }
                }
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
        let first = a.enter("org_a", limits(100, 0, 5_000)).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for i in 0..5 {
            let order = order.clone();
            tasks.push(tokio::spawn(async move {
                let turn = a.enter("org_a", limits(100, 0, 5_000)).await.unwrap();
                order.lock().unwrap().push(format!("a{i}"));
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(turn);
            }));
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let o = order.clone();
        tasks.push(tokio::spawn(async move {
            let turn = a.enter("org_b", limits(100, 0, 5_000)).await.unwrap();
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
        let held = a.enter("org_a", limits(100, 0, 5_000)).await.unwrap();
        let o2 = Arc::new(Mutex::new(Vec::new()));
        let mut t2 = Vec::new();
        for i in 0..3 {
            let o2 = o2.clone();
            t2.push(tokio::spawn(async move {
                let turn = a.enter("org_a", limits(100, 0, 5_000)).await.unwrap();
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
            let turn = a.enter("org_c", limits(100, 0, 5_000)).await.unwrap();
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
        let held = a.enter("o", limits(1, 0, 1_000)).await.unwrap();
        let waiting = tokio::spawn(async move { a.enter("o", limits(1, 0, 1_000)).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(a.enter("o", limits(1, 0, 1_000)).await.err(), Some(Busy::Full));
        assert_eq!(a.enter("p", limits(10, 1, 50)).await.err(), Some(Busy::Waited));
        drop(held);
        assert!(waiting.await.unwrap().is_ok());
        // The model is free again after the waiting turn ended
        assert!(a.enter("o", limits(1, 0, 50)).await.is_ok());
    }

    #[tokio::test]
    async fn an_org_limit_leaves_room_for_others() {
        let a = leak();
        let _held = a.enter("x", limits(10, 1, 2_000)).await.unwrap();
        let _w = tokio::spawn(async move { a.enter("x", limits(10, 1, 2_000)).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(a.enter("x", limits(10, 1, 50)).await.err(), Some(Busy::Full));
        assert_eq!(a.enter("y", limits(10, 1, 50)).await.err(), Some(Busy::Waited), "y may queue (and here times out)");
    }

    #[tokio::test]
    async fn as_many_turns_run_as_the_model_has_slots() {
        let a = leak();
        let two = Limits { capacity: 2, ..limits(10, 0, 50) };
        let first = a.enter("org_a", two).await.unwrap();
        let _second = a.enter("org_b", two).await.unwrap();
        // The third waits for a slot and gets it when one ends
        let waiting = tokio::spawn(async move { a.enter("org_c", Limits { capacity: 2, ..limits(10, 0, 5_000) }).await.is_ok() });
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(a.queued(), 1);
        drop(first);
        assert!(waiting.await.unwrap());
        assert_eq!(a.queued(), 0);
    }
}
