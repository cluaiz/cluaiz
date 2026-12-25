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
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, LazyLock, Mutex};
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
            let Some((_, model, tx)) = queue.pop_front() else { continue };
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
        state.release();
    }
}

impl State {
    /// A running turn ended: its slot goes to the next waiting turn, if it may start now
    fn release(&mut self) {
        self.running = self.running.saturating_sub(1);
        if self.running == 0 {
            self.running_org = None;
        }
        self.pass_on();
    }

    /// Takes waiting turn `id` of `org` out of the queue, if it is still there
    fn leave(&mut self, org: &str, id: u64) {
        if let Some(queue) = self.waiting.get_mut(org) {
            queue.retain(|(waiting, _, _)| *waiting != id);
            if queue.is_empty() {
                self.waiting.remove(org);
                self.order.retain(|o| o != org);
            }
        }
    }
}

/// A turn in the queue. Dropped without being granted (its request went away: the client left, a
/// timeout around the request), it leaves the queue; dropped after its slot was given but before it
/// took it, it gives the slot back to the next waiting turn. Without this a granted slot nobody took
/// stayed counted as running, and with one slot every later chat answered `busy` until a restart.
struct Waiting {
    admission: &'static Admission,
    org: String,
    id: u64,
    rx: oneshot::Receiver<()>,
    /// Set once the turn was taken or its place given up, so the slot is counted back once only
    done: bool,
}

impl Waiting {
    /// The slot was given: the turn now holds it
    fn take(mut self) -> Turn {
        self.done = true;
        Turn { admission: self.admission }
    }

    /// Waits for the slot, at most `timeout` or until `cancel` is set. If this future is dropped
    /// first, or the turn is cancelled, `Drop` cleans up.
    async fn wait(mut self, timeout: Duration, cancel: Option<Arc<AtomicBool>>) -> Result<Turn, Busy> {
        let cancelled = async {
            while !stopped(&cancel) {
                tokio::time::sleep(CANCEL_CHECK).await;
            }
        };
        let granted = tokio::select! {
            biased;
            granted = &mut self.rx => granted.is_ok(),
            () = cancelled, if cancel.is_some() => return Err(Busy::Cancelled),
            () = tokio::time::sleep(timeout) => false,
        };
        if granted { Ok(self.take()) } else { self.give_up() }
    }

    /// The wait ended without the grant being seen. A grant that came in the same moment is taken
    /// (the slot is already counted for this turn); otherwise the turn leaves the queue.
    fn give_up(mut self) -> Result<Turn, Busy> {
        let mut state = self.admission.state.lock().unwrap_or_else(|e| e.into_inner());
        self.done = true;
        if self.rx.try_recv().is_ok() {
            return Ok(Turn { admission: self.admission });
        }
        state.leave(&self.org, self.id);
        // A turn of another model that waited at the head may have kept others back
        state.pass_on();
        Err(Busy::Waited)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        // Grants are sent under this lock, so the turn is either still queued or already granted
        let mut state = self.admission.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.rx.try_recv().is_ok() {
            state.release();
        } else {
            state.leave(&self.org, self.id);
            state.pass_on();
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
    /// Its caller stopped it while it waited
    Cancelled,
}

/// How often a waiting turn looks whether its caller stopped it
const CANCEL_CHECK: Duration = Duration::from_millis(25);

fn stopped(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Acquire))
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
        self.enter_unless(org, model, limits, None).await
    }

    /// `enter`, and leaves the queue soon after `cancel` is set: a stopped turn keeps no place in it
    pub async fn enter_unless(&'static self, org: &str, model: &str, limits: Limits, cancel: Option<Arc<AtomicBool>>) -> Result<Turn, Busy> {
        if stopped(&cancel) {
            return Err(Busy::Cancelled);
        }
        let waiting = {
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
            Waiting { admission: self, org: org.to_string(), id, rx, done: false }
        };
        waiting.wait(limits.timeout, cancel).await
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

    /// Lets the other tasks run until `reached` holds (the queue state decides, not a sleep)
    async fn wait_until(mut reached: impl FnMut() -> bool) {
        let waited = tokio::time::timeout(Duration::from_secs(5), async {
            while !reached() {
                tokio::task::yield_now().await;
            }
        });
        waited.await.expect("the expected queue state was not reached in 5 s");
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
                drop(turn);
            }));
            // Each one queued before the next is sent, so they queue in this order
            wait_until(|| a.queued() == i + 1).await;
        }
        let o = order.clone();
        tasks.push(tokio::spawn(async move {
            let turn = a.enter("org_b", "m", limits(100, 0, 5_000)).await.unwrap();
            o.lock().unwrap().push("b".into());
            drop(turn);
        }));
        wait_until(|| a.queued() == 6).await;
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
        // a0 holds the model until it is told to end, so c queues while a0 runs
        let (end_a0, a0_may_end) = oneshot::channel::<()>();
        let mut a0_may_end = Some(a0_may_end);
        for i in 0..3 {
            let o2 = o2.clone();
            let may_end = a0_may_end.take();
            t2.push(tokio::spawn(async move {
                let turn = a.enter("org_a", "m", limits(100, 0, 5_000)).await.unwrap();
                o2.lock().unwrap().push(format!("a{i}"));
                if let Some(may_end) = may_end {
                    may_end.await.unwrap();
                }
                drop(turn);
            }));
            wait_until(|| a.queued() == i + 1).await;
        }
        drop(held);
        wait_until(|| o2.lock().unwrap().len() == 1).await; // a0 runs now
        let o = o2.clone();
        t2.push(tokio::spawn(async move {
            let turn = a.enter("org_c", "m", limits(100, 0, 5_000)).await.unwrap();
            o.lock().unwrap().push("c".into());
            drop(turn);
        }));
        wait_until(|| a.queued() == 3).await; // a1, a2 and c wait
        end_a0.send(()).unwrap();
        for t in t2 {
            t.await.unwrap();
        }
        let got = o2.lock().unwrap().clone();
        assert_eq!(got[..2], ["a0".to_string(), "c".to_string()], "{got:?}");
        assert_eq!(order.len(), 6);
    }

    #[tokio::test]
    async fn a_full_queue_and_a_long_wait_are_busy() {
        let a = leak();
        let held = a.enter("o", "m", limits(1, 0, 1_000)).await.unwrap();
        let waiting = tokio::spawn(async move { a.enter("o", "m", limits(1, 0, 1_000)).await.map(|_| ()) });
        wait_until(|| a.queued() == 1).await;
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
        wait_until(|| a.queued() == 1).await;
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
        wait_until(|| a.queued() == 1).await;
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
        wait_until(|| a.queued() == 1).await;
        let later = turn_of("p", "small", order.clone());
        wait_until(|| a.queued() == 2).await;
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

    fn running(a: &Admission) -> usize {
        a.state.lock().unwrap().running
    }

    /// Polls a future once, as a request handler is polled before its client goes away
    async fn poll_once<F: std::future::Future + Unpin>(f: &mut F) -> Option<F::Output> {
        std::future::poll_fn(|cx| std::task::Poll::Ready(match std::pin::Pin::new(&mut *f).poll(cx) {
            std::task::Poll::Ready(out) => Some(out),
            std::task::Poll::Pending => None,
        }))
        .await
    }

    #[tokio::test]
    async fn a_slot_given_to_a_turn_that_went_away_goes_to_the_next() {
        let a = leak();
        let held = a.enter("o", "m", limits(10, 0, 5_000)).await.unwrap();
        let mut gone = Box::pin(a.enter("o", "m", limits(10, 0, 5_000)));
        assert!(poll_once(&mut gone).await.is_none(), "the second turn queues");
        // Same organisation, so it waits behind `gone` (another one would go first, round robin)
        let next = tokio::spawn(async move { a.enter("o", "m", limits(10, 0, 2_000)).await.is_ok() });
        wait_until(|| a.queued() == 2).await;
        assert_eq!(a.queued(), 2);
        drop(held); // the slot is given to `gone`
        assert_eq!(a.queued(), 1, "`gone` was granted, `next` still waits");
        assert_eq!(running(a), 1);
        drop(gone); // its request went away before it saw the grant
        assert!(next.await.unwrap(), "the next waiting turn gets the slot");
        assert_eq!(running(a), 0);
        assert!(a.enter("o", "m", limits(10, 0, 50)).await.is_ok(), "no slot is lost");
        assert_eq!(running(a), 0);
    }

    #[tokio::test]
    async fn a_turn_dropped_while_queued_leaves_the_queue() {
        let a = leak();
        let held = a.enter("o", "m", limits(10, 0, 5_000)).await.unwrap();
        let mut gone = Box::pin(a.enter("o", "m", limits(10, 0, 5_000)));
        assert!(poll_once(&mut gone).await.is_none());
        let next = tokio::spawn(async move { a.enter("o", "m", limits(10, 0, 2_000)).await.is_ok() });
        wait_until(|| a.queued() == 2).await;
        assert_eq!(a.queued(), 2);
        drop(gone);
        assert_eq!(a.queued(), 1, "the dropped turn keeps no place");
        assert_eq!(running(a), 1);
        drop(held);
        assert!(next.await.unwrap());
        assert_eq!((running(a), a.queued()), (0, 0));
    }

    /// Queues a turn the way `enter` does, without waiting yet
    fn queue_by_hand(a: &'static Admission, org: &str) -> Waiting {
        let mut state = a.state.lock().unwrap();
        let (tx, rx) = oneshot::channel();
        state.next_id += 1;
        let id = state.next_id;
        state.order.push_back(org.to_string());
        state.waiting.entry(org.to_string()).or_default().push_back((id, "m".to_string(), tx));
        Waiting { admission: a, org: org.to_string(), id, rx, done: false }
    }

    #[tokio::test]
    async fn a_grant_that_comes_with_the_timeout_is_counted_once() {
        let a = leak();
        let held = a.enter("o", "m", limits(10, 0, 5_000)).await.unwrap();
        let late = queue_by_hand(a, "o");
        drop(held); // the grant is sent in the moment the wait runs out
        let turn = late.give_up().expect("the grant that came is taken");
        assert_eq!((running(a), a.queued()), (1, 0));
        drop(turn);
        assert_eq!(running(a), 0);
        // Without a grant the turn leaves the queue and the running turn keeps its slot
        let held = a.enter("o", "m", limits(10, 0, 5_000)).await.unwrap();
        let late = queue_by_hand(a, "o");
        assert_eq!(late.give_up().err(), Some(Busy::Waited));
        assert_eq!((running(a), a.queued()), (1, 0));
        drop(held);
        assert_eq!(running(a), 0);
        assert!(a.enter("o", "m", limits(10, 0, 50)).await.is_ok());
    }

    struct Inside(Arc<std::sync::atomic::AtomicUsize>);

    impl Inside {
        fn count(inside: Arc<std::sync::atomic::AtomicUsize>, most: &std::sync::atomic::AtomicUsize) -> Self {
            let now = inside.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            most.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
            Self(inside)
        }
    }

    impl Drop for Inside {
        fn drop(&mut self) {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn many_turns_that_time_out_or_go_away_never_lose_or_exceed_a_slot() {
        let a = leak();
        let slots = 2;
        let inside = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let most = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut tasks = Vec::new();
        for _ in 0..600 {
            let (inside, most) = (inside.clone(), most.clone());
            let wait = 1 + next() % 4;
            let hold = next() % 3;
            let org = ["a", "b", "c"][(next() % 3) as usize];
            let lim = Limits { capacity: slots, ..limits(1_000, 0, wait) };
            let task = tokio::spawn(async move {
                if let Ok(_turn) = a.enter(org, "m", lim).await {
                    // Counted down before the turn ends, also when the task is aborted here
                    let _inside = Inside::count(inside, &most);
                    assert!(running(a) <= slots, "more turns run than slots");
                    tokio::time::sleep(Duration::from_millis(hold)).await;
                }
            });
            // Some requests go away while they wait or right after their grant
            if next() % 3 == 0 {
                let abort = task.abort_handle();
                let after = next() % 3;
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(after)).await;
                    abort.abort();
                });
            }
            tasks.push(task);
            if next() % 4 == 0 {
                tokio::task::yield_now().await;
            }
        }
        for t in tasks {
            let _ = t.await;
        }
        assert!(most.load(std::sync::atomic::Ordering::SeqCst) <= slots);
        assert_eq!((running(a), a.queued()), (0, 0), "every slot came back");
        assert!(a.enter("o", "m", Limits { capacity: slots, ..limits(10, 0, 50) }).await.is_ok());
    }

    #[tokio::test]
    async fn a_stopped_turn_leaves_the_queue_and_the_next_one_runs() {
        let a = leak();
        let held = a.enter("o", "m", limits(1, 0, 5_000)).await.unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let stopped = tokio::spawn(async move { a.enter_unless("o", "m", limits(1, 0, 5_000), Some(flag)).await.err() });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(a.queued(), 1);
        cancel.store(true, Ordering::Release);
        let left = tokio::time::timeout(Duration::from_millis(500), stopped).await;
        assert_eq!(left.expect("still queued after its caller stopped it").unwrap(), Some(Busy::Cancelled));
        assert_eq!(a.queued(), 0);
        let next = tokio::spawn(async move { a.enter("o", "m", limits(1, 0, 5_000)).await.is_ok() });
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(held);
        assert!(next.await.unwrap());
        assert_eq!(a.enter_unless("o", "m", limits(1, 0, 50), Some(cancel)).await.err(), Some(Busy::Cancelled));
        assert!(a.enter("o", "m", limits(1, 0, 50)).await.is_ok(), "no slot is lost");
    }

    #[tokio::test]
    async fn turns_of_the_same_model_share_the_slots() {
        let a = leak();
        let two = Limits { capacity: 2, ..limits(10, 0, 200) };
        let _x = a.enter("o", "m", two).await.unwrap();
        assert!(a.enter("p", "m", two).await.is_ok());
    }
}
