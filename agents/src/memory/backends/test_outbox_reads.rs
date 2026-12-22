//! Outbox reads while the sender and deletes run: a fake remote store pauses each read on a
//! channel, so every interleaving below happens in the same order on every run.
use super::*;
use super::tests::message;
use crate::memory::backends::{Generic, tests::RamBackend};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

const WAIT: Duration = Duration::from_secs(10);

/// A remote store whose reads take their snapshot, then wait until the test lets them go
struct Gate {
    inner: Generic<RamBackend>,
    pauses: Mutex<VecDeque<(Sender<()>, Receiver<()>)>>,
    reads: AtomicUsize,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self { inner: Generic::new(RamBackend::default()), pauses: Mutex::new(VecDeque::new()), reads: AtomicUsize::new(0) })
    }

    /// The next read pauses after its snapshot: `entered` says it is there, `go` lets it return
    fn arm(&self) -> (Receiver<()>, Sender<()>) {
        let (entered_tx, entered) = channel();
        let (go, go_rx) = channel();
        self.pauses.lock().unwrap().push_back((entered_tx, go_rx));
        (entered, go)
    }

    fn pause(&self) {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let pause = self.pauses.lock().unwrap().pop_front();
        if let Some((entered, go)) = pause {
            entered.send(()).unwrap();
            go.recv_timeout(WAIT).unwrap();
        }
    }
}

impl EventStore for Gate {
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> { self.inner.append(session, events) }
    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> { self.inner.put_events(session, events) }
    fn last_seq(&self, session: &str) -> Result<u64> { self.inner.last_seq(session) }
    fn sync(&self, session: &str) -> Result<()> { self.inner.sync(session) }
    fn read(&self, session: &str) -> Result<ReadLog> {
        let log = self.inner.read(session)?;
        self.pause();
        Ok(log)
    }
    fn read_page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
        let page = self.inner.read_page(session, before, limit)?;
        self.pause();
        Ok(page)
    }
    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> { self.inner.put_blob(session, bytes) }
    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> { self.inner.get_blob(session, reference) }
    fn delete_session(&self, session: &str) -> Result<DeleteReport> { self.inner.delete_session(session) }
    fn header(&self, session: &str) -> Result<Option<SessionHeader>> { self.inner.header(session) }
    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> { self.inner.set_header(session, change) }
    fn put_header(&self, header: &SessionHeader) -> Result<()> { self.inner.put_header(header) }
    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> { self.inner.list_sessions(filter) }
}

fn outbox(gate: &Arc<Gate>, name: &str) -> (Arc<Outbox>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("cluaiz-outbox-reads-{name}-{}", uuid::Uuid::new_v4().simple()));
    (Arc::new(Outbox::new(gate.clone(), dir.clone())), dir)
}

fn texts(events: &[Event]) -> Vec<String> {
    events.iter().map(|e| e.data["text"].as_str().unwrap_or_default().to_string()).collect()
}

fn seqs(events: &[Event]) -> Vec<u64> {
    events.iter().map(|e| e.seq).collect()
}

/// The queue read before the remote log held 11, the remote log ended at 10; then 11 was sent,
/// 12 queued and sent, 13 queued. A read that joins its two queue reads returned 1..11 and 13.
#[test]
fn an_event_queued_and_sent_during_a_read_is_not_lost() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "lost");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", (1..=10).map(|n| message(&n.to_string())).collect()).unwrap();
    outbox.shared.send_session("s").unwrap();
    outbox.append("s", vec![message("11")]).unwrap();
    let (entered, go) = gate.arm();
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read("s").unwrap()) };
    entered.recv_timeout(WAIT).unwrap();
    outbox.shared.send_session("s").unwrap();
    outbox.append("s", vec![message("12")]).unwrap();
    outbox.shared.send_session("s").unwrap();
    outbox.append("s", vec![message("13")]).unwrap();
    go.send(()).unwrap();
    let log = reader.join().unwrap();
    assert_eq!(seqs(&log.events), (1..=13).collect::<Vec<u64>>());
    assert_eq!(texts(&log.events).last().map(String::as_str), Some("13"));
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}

/// A session deleted and started again during a read: the read gives the new session only
#[test]
fn a_session_deleted_and_restarted_during_a_read_is_not_mixed() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "deleted");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", vec![message("old 1"), message("old 2"), message("old 3")]).unwrap();
    outbox.shared.send_session("s").unwrap();
    let (entered, go) = gate.arm();
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read("s").unwrap()) };
    entered.recv_timeout(WAIT).unwrap();
    outbox.delete_session("s").unwrap();
    outbox.append("s", vec![message("new")]).unwrap();
    go.send(()).unwrap();
    let log = reader.join().unwrap();
    assert_eq!(texts(&log.events), ["new"]);
    assert_eq!(seqs(&log.events), [1]);
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}

/// A read waiting on the remote store does not hold the session: an append returns meanwhile
#[test]
fn an_append_during_a_paused_remote_read_returns_at_once() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "append");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", vec![message("first")]).unwrap();
    outbox.shared.send_session("s").unwrap();
    let (entered, go) = gate.arm();
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read("s").unwrap()) };
    entered.recv_timeout(WAIT).unwrap();
    let (done, appended) = channel();
    let writer = { let outbox = outbox.clone(); std::thread::spawn(move || { let result = outbox.append("s", vec![message("second")]).map(|e| e[0].seq); done.send(result.is_ok()).unwrap(); result }) };
    assert_eq!(appended.recv_timeout(Duration::from_secs(5)), Ok(true), "the append waited for the read");
    assert_eq!(writer.join().unwrap().unwrap(), 2);
    go.send(()).unwrap();
    let log = reader.join().unwrap();
    assert_eq!(texts(&log.events), ["first", "second"]);
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}

/// Events leave the queue during every optimistic try: the last try holds the lock across the
/// remote read and gives every event
#[test]
fn a_read_that_keeps_changing_falls_back_to_the_locked_read() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "fallback");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", vec![message("1"), message("2")]).unwrap();
    outbox.shared.send_session("s").unwrap();
    let pauses: Vec<_> = (0..=OPTIMISTIC_TRIES).map(|_| gate.arm()).collect();
    let reads_before = gate.reads.load(Ordering::SeqCst);
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read("s").unwrap()) };
    for (index, (entered, go)) in pauses.into_iter().enumerate() {
        entered.recv_timeout(WAIT).unwrap();
        if index < OPTIMISTIC_TRIES {
            outbox.append("s", vec![message(&(index + 3).to_string())]).unwrap();
            outbox.shared.send_session("s").unwrap();
        } else {
            assert!(outbox.shared.lock("s").try_lock().is_err(), "the last try holds the session's lock");
        }
        go.send(()).unwrap();
    }
    let log = reader.join().unwrap();
    assert_eq!(texts(&log.events), ["1", "2", "3", "4"]);
    assert_eq!(seqs(&log.events), [1, 2, 3, 4]);
    assert_eq!(gate.reads.load(Ordering::SeqCst) - reads_before, OPTIMISTIC_TRIES + 1);
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}

/// The same for a page: the queued events it was bounded by leave during every try
#[test]
fn a_page_that_keeps_changing_falls_back_to_the_locked_read() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "page");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", (1..=5).map(|n| message(&n.to_string())).collect()).unwrap();
    outbox.shared.send_session("s").unwrap();
    outbox.append("s", vec![message("6"), message("7")]).unwrap();
    let pauses: Vec<_> = (0..=OPTIMISTIC_TRIES).map(|_| gate.arm()).collect();
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read_page("s", None, 4).unwrap()) };
    for (index, (entered, go)) in pauses.into_iter().enumerate() {
        entered.recv_timeout(WAIT).unwrap();
        if index < OPTIMISTIC_TRIES {
            outbox.append("s", vec![message(&(index + 8).to_string())]).unwrap();
            outbox.shared.send_session("s").unwrap();
        } else {
            assert!(outbox.shared.lock("s").try_lock().is_err(), "the last try holds the session's lock");
        }
        go.send(()).unwrap();
    }
    let page = reader.join().unwrap();
    assert_eq!(seqs(&page.events), [6, 7, 8, 9]);
    assert_eq!(texts(&page.events), ["6", "7", "8", "9"]);
    assert!(page.more);
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}

/// One send during a paged read: the page is read again and stays whole and in order
#[test]
fn a_page_read_while_its_queue_is_sent_is_whole() {
    let gate = Gate::new();
    let (outbox, dir) = outbox(&gate, "page-once");
    let sender = outbox.shared.queue.sender.lock().unwrap();
    outbox.append("s", (1..=5).map(|n| message(&n.to_string())).collect()).unwrap();
    outbox.shared.send_session("s").unwrap();
    outbox.append("s", vec![message("6"), message("7")]).unwrap();
    let (entered, go) = gate.arm();
    let reader = { let outbox = outbox.clone(); std::thread::spawn(move || outbox.read_page("s", None, 4).unwrap()) };
    entered.recv_timeout(WAIT).unwrap();
    outbox.shared.send_session("s").unwrap();
    go.send(()).unwrap();
    let page = reader.join().unwrap();
    assert_eq!(seqs(&page.events), [4, 5, 6, 7]);
    drop(sender);
    let _ = std::fs::remove_dir_all(dir);
}
