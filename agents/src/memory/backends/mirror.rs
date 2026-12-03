//! One chat in several stores: the primary takes every write and answers every read; each replica
//! gets the new events in order from a background sender. A replica's own last seq is its cursor,
//! so nothing else has to be saved: a replica that was down only falls behind and catches up when
//! it is back, and the unique event ids make a repeat harmless.

use super::{blob_refs, copy_chat};
use crate::memory::events::{Event, NewEvent};
use crate::memory::store::{ChatFilter, ChatHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog};
use anyhow::Result;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// How often every chat is compared with every replica (catch-up after a replica was down)
const FULL_PASS: Duration = Duration::from_secs(300);
/// How soon a failed replica is tried again
const RETRY: Duration = Duration::from_secs(15);

/// Where one replica stands
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct ReplicaStatus {
    pub name: String,
    pub last_synced: Option<String>,
    pub last_error: Option<String>,
    /// Chats and events the replica was missing at the last check
    pub chats_behind: usize,
    pub events_behind: u64,
}

struct Shared {
    primary: Arc<dyn EventStore>,
    replicas: Vec<(String, Arc<dyn EventStore>)>,
    queue: Mutex<(HashSet<String>, bool)>,
    wake: Condvar,
    status: Mutex<BTreeMap<String, ReplicaStatus>>,
}

pub struct Mirror {
    shared: Arc<Shared>,
}

impl Mirror {
    pub fn new(primary: Arc<dyn EventStore>, replicas: Vec<(String, Arc<dyn EventStore>)>) -> Self {
        let status = replicas.iter().map(|(name, _)| (name.clone(), ReplicaStatus { name: name.clone(), ..Default::default() })).collect();
        let shared = Arc::new(Shared { primary, replicas, queue: Mutex::new((HashSet::new(), true)), wake: Condvar::new(), status: Mutex::new(status) });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new().name("cluaiz-mirror".into()).spawn(move || sender(weak)).expect("mirror thread");
        Self { shared }
    }

    pub fn status(&self) -> Vec<ReplicaStatus> {
        self.shared.status.lock().unwrap().values().cloned().collect()
    }

    /// Brings every replica up to date now and waits (tests, and the status page's "sync now")
    pub fn sync_now(&self) {
        self.shared.full_pass();
    }

    fn queue(&self, chat: &str) {
        self.shared.queue.lock().unwrap().0.insert(chat.to_string());
        self.shared.wake.notify_one();
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Shared {
    /// Sends one chat to one replica: the events after the replica's last seq (read from the end
    /// of the primary, so the cost follows what is missing), their blobs, and the header
    fn send(&self, replica: &dyn EventStore, chat: &str) -> Result<u64> {
        let have = replica.last_seq(chat)?;
        let last = self.primary.last_seq(chat)?;
        if have >= last {
            if let Some(header) = self.primary.header(chat)? {
                if replica.header(chat)?.as_ref() != Some(&header) {
                    replica.put_header(&header)?;
                }
            }
            return Ok(0);
        }
        if have == 0 {
            return Ok(copy_chat(&*self.primary, replica, chat)? as u64);
        }
        let events: Vec<Event> = self.primary.read_page(chat, None, (last - have) as usize)?.events.into_iter().filter(|e| e.seq > have).collect();
        for event in &events {
            for reference in blob_refs(event) {
                if replica.get_blob(chat, &reference).is_err() {
                    replica.put_blob(chat, &self.primary.get_blob(chat, &reference)?)?;
                }
            }
        }
        let added = replica.put_events(chat, events)? as u64;
        if let Some(header) = self.primary.header(chat)? {
            replica.put_header(&header)?;
        }
        Ok(added)
    }

    fn send_chats(&self, chats: &[String]) -> bool {
        let mut all_ok = true;
        for (name, replica) in &self.replicas {
            let (mut behind_chats, mut behind_events, mut error) = (0, 0, None);
            for chat in chats {
                match self.send(&**replica, chat) {
                    Ok(_) => {}
                    Err(e) => {
                        behind_chats += 1;
                        let missing = self.primary.last_seq(chat).unwrap_or(0).saturating_sub(replica.last_seq(chat).unwrap_or(0));
                        behind_events += missing;
                        error = Some(format!("{e:#}"));
                    }
                }
            }
            let mut status = self.status.lock().unwrap();
            let entry = status.entry(name.clone()).or_default();
            if let Some(e) = error {
                all_ok = false;
                entry.last_error = Some(e);
                entry.chats_behind = behind_chats;
                entry.events_behind = behind_events;
            } else {
                entry.last_error = None;
                entry.last_synced = Some(now_rfc3339());
                entry.chats_behind = 0;
                entry.events_behind = 0;
            }
        }
        all_ok
    }

    fn full_pass(&self) -> bool {
        let chats: Vec<String> = self.primary.list_chats(&ChatFilter::default()).map(|h| h.into_iter().map(|h| h.id).collect()).unwrap_or_default();
        self.send_chats(&chats)
    }
}

fn sender(shared: Weak<Shared>) {
    let mut next_full = Instant::now();
    let mut failed: HashSet<String> = HashSet::new();
    loop {
        let Some(strong) = shared.upgrade() else { return };
        let (chats, full) = {
            let mut queue = strong.queue.lock().unwrap();
            if queue.0.is_empty() && !queue.1 && failed.is_empty() {
                let wait = next_full.saturating_duration_since(Instant::now()).min(RETRY);
                queue = strong.wake.wait_timeout(queue, wait).unwrap().0;
            }
            let chats: HashSet<String> = std::mem::take(&mut queue.0);
            let full = std::mem::take(&mut queue.1) || Instant::now() >= next_full;
            (chats, full)
        };
        if full {
            next_full = Instant::now() + FULL_PASS;
            if strong.full_pass() {
                failed.clear();
            }
        } else {
            let mut list: Vec<String> = chats.into_iter().chain(failed.drain()).collect();
            list.sort();
            list.dedup();
            if !list.is_empty() && !strong.send_chats(&list) {
                failed.extend(list);
                drop(strong);
                std::thread::sleep(RETRY.min(Duration::from_secs(1)));
                continue;
            }
        }
        drop(strong);
    }
}

impl EventStore for Mirror {
    fn append(&self, chat: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        let written = self.shared.primary.append(chat, events)?;
        if !written.is_empty() {
            self.queue(chat);
        }
        Ok(written)
    }
    fn put_events(&self, chat: &str, events: Vec<Event>) -> Result<usize> {
        let added = self.shared.primary.put_events(chat, events)?;
        self.queue(chat);
        Ok(added)
    }
    fn last_seq(&self, chat: &str) -> Result<u64> {
        self.shared.primary.last_seq(chat)
    }
    fn sync(&self, chat: &str) -> Result<()> {
        self.shared.primary.sync(chat)?;
        self.queue(chat);
        Ok(())
    }
    fn read(&self, chat: &str) -> Result<ReadLog> {
        self.shared.primary.read(chat)
    }
    fn read_shared(&self, chat: &str) -> Result<Arc<ReadLog>> {
        self.shared.primary.read_shared(chat)
    }
    fn read_page(&self, chat: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.shared.primary.read_page(chat, before_seq, limit)
    }
    fn put_blob(&self, chat: &str, bytes: &[u8]) -> Result<String> {
        self.shared.primary.put_blob(chat, bytes)
    }
    fn get_blob(&self, chat: &str, reference: &str) -> Result<Vec<u8>> {
        self.shared.primary.get_blob(chat, reference)
    }
    fn delete_chat(&self, chat: &str) -> Result<DeleteReport> {
        let report = self.shared.primary.delete_chat(chat)?;
        for (name, replica) in &self.shared.replicas {
            if let Err(e) = replica.delete_chat(chat) {
                tracing::warn!("⚠️ [Memory] Chat {} not deleted from replica {}: {:#}", chat, name, e);
            }
        }
        Ok(report)
    }
    fn header(&self, chat: &str) -> Result<Option<ChatHeader>> {
        self.shared.primary.header(chat)
    }
    fn set_header(&self, chat: &str, change: HeaderChange) -> Result<ChatHeader> {
        let header = self.shared.primary.set_header(chat, change)?;
        self.queue(chat);
        Ok(header)
    }
    fn put_header(&self, header: &ChatHeader) -> Result<()> {
        self.shared.primary.put_header(header)?;
        self.queue(&header.id);
        Ok(())
    }
    fn list_chats(&self, filter: &ChatFilter) -> Result<Vec<ChatHeader>> {
        self.shared.primary.list_chats(filter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::tests::RamBackend;
    use crate::memory::backends::Generic;
    use crate::memory::store::JsonlStore;

    #[test]
    fn test_mirror_store_conformance() {
        let mirror = Mirror::new(Arc::new(Generic::new(RamBackend::default())), vec![("r1".into(), Arc::new(Generic::new(RamBackend::default())))]);
        crate::memory::store::tests::conformance(&mirror);
    }

    #[test]
    fn test_one_chat_in_three_replicas_and_a_late_one_catches_up() {
        let root = std::env::temp_dir().join(format!("cluaiz-mirror-test-{}", uuid::Uuid::new_v4().simple()));
        let primary: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let r1: Arc<dyn EventStore> = Arc::new(JsonlStore::new(root.join("r1")));
        let r2: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let r3: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let mirror = Mirror::new(primary.clone(), vec![("r1".into(), r1.clone()), ("r2".into(), r2.clone()), ("r3".into(), r3.clone())]);
        let message = |t: &str| NewEvent::new("message", serde_json::json!({ "role": "user", "text": t }));
        mirror.append("c", vec![message("a"), message("b")]).unwrap();
        mirror.set_header("c", HeaderChange { title: Some(Some("T".into())), ..Default::default() }).unwrap();
        mirror.sync_now();
        for replica in [&r1, &r2, &r3] {
            assert_eq!(replica.read("c").unwrap().events, primary.read("c").unwrap().events);
            assert_eq!(replica.header("c").unwrap().unwrap().title.as_deref(), Some("T"));
        }
        // A fourth store joins late (it was down): it gets everything once, then only what is new
        let late: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let joined = Mirror::new(primary.clone(), vec![("late".into(), late.clone())]);
        joined.sync_now();
        joined.append("c", vec![message("c")]).unwrap();
        joined.sync_now();
        joined.sync_now();
        assert_eq!(late.read("c").unwrap().events.iter().map(|e| e.seq).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(joined.status()[0].last_error.is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
