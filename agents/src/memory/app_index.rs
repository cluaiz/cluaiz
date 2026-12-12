//! A small index of a session's App messages, so `sessions.put_messages` finds what changed without
//! reading the whole log: for each message id its order and a hash of its newest version, and the
//! last seq the index covers. It is a cache of `app_messages::fold`: the log stays the truth.
//!
//! Kept in RAM and in `<CLUAIZ_HOME>/memory/app_index/<session>.json` (outside the session folder, so
//! a remote session's local copy rules are not touched). The index is used only when the session's
//! last seq is the one it covers, or newer events can be read after it (then they are applied); a
//! session whose last seq is lower, a missing or unreadable file, or a session still showing its
//! native transcript (no App records yet) is read whole once and the index is built again.
//! Run 101: the whole-log read cost 341 ms after a restart at 9,000 messages.

use super::app_messages::{self, DELETED, KIND};
use super::events::{Event, NewEvent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppIndex {
    /// The last seq of the session this index covers
    pub last_seq: u64,
    /// The session has no App records yet: its view is the native transcript (not indexed)
    pub native: bool,
    /// Message ids in the order `fold` gives them
    pub order: Vec<String>,
    /// Message id: hash of its newest version
    pub hashes: HashMap<String, u64>,
}

static KEPT: LazyLock<Mutex<HashMap<String, AppIndex>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// FNV-1a over the message's JSON: stable across builds, since the hash is saved
fn hash(message: &Value) -> u64 {
    serde_json::to_vec(message).unwrap_or_default().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

fn message_id(message: &Value) -> Option<&str> {
    message.get("id").and_then(Value::as_str).filter(|id| !id.is_empty())
}

impl AppIndex {
    /// The index of a whole log
    pub fn build(events: &[Event]) -> Self {
        let native = app_messages::native_messages(events).is_some();
        let mut index = AppIndex { native, ..Default::default() };
        index.apply(events);
        index.native = native;
        index
    }

    /// Takes in events that followed the ones already indexed (in seq order)
    pub fn apply(&mut self, events: &[Event]) {
        for event in events {
            self.last_seq = self.last_seq.max(event.seq);
            let Some(id) = event.str("msg_id") else { continue };
            match event.kind.as_str() {
                KIND => {
                    let Some(message) = event.data.get("message") else { continue };
                    self.native = false;
                    if self.hashes.insert(id.to_string(), hash(message)).is_none() {
                        self.order.push(id.to_string());
                    }
                }
                DELETED => {
                    self.native = false;
                    if self.hashes.remove(id).is_some() {
                        self.order.retain(|o| o != id);
                    }
                }
                _ => {}
            }
        }
    }

    /// The same events as `app_messages::changes(fold, wanted, replace)`, from the hashes
    pub fn changes(&self, wanted: &[Value], replace: bool) -> Result<Vec<NewEvent>, String> {
        let mut events = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, message) in wanted.iter().enumerate() {
            let id = message_id(message).ok_or_else(|| format!("messages[{i}] has no id"))?;
            if !seen.insert(id) {
                return Err(format!("messages[{i}]: the id '{id}' is sent twice"));
            }
            if self.hashes.get(id) != Some(&hash(message)) {
                events.push(NewEvent::new(KIND, json!({ "msg_id": id, "message": message })));
            }
        }
        if replace {
            for id in &self.order {
                if !seen.contains(id.as_str()) {
                    events.push(NewEvent::new(DELETED, json!({ "msg_id": id })));
                }
            }
        }
        Ok(events)
    }

    /// How many messages the App view has (not for a native session)
    pub fn total(&self) -> usize {
        self.order.len()
    }
}

fn path(session: &str) -> PathBuf {
    super::memory_root().join("app_index").join(format!("{}.json", super::session_stem(session)))
}

/// The saved index of a session, if any
pub fn load(session: &str) -> Option<AppIndex> {
    if let Some(index) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).get(session) {
        return Some(index.clone());
    }
    let index: AppIndex = serde_json::from_slice(&std::fs::read(path(session)).ok()?).ok()?;
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).insert(session.to_string(), index.clone());
    Some(index)
}

/// Keeps the index in RAM and on disk (a failed write only costs a full read later)
pub fn save(session: &str, index: &AppIndex) {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).insert(session.to_string(), index.clone());
    let file = path(session);
    let write = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(index).unwrap_or_default())?;
        std::fs::rename(&tmp, &file)
    };
    if let Err(e) = write() {
        tracing::warn!("⚠️ [Memory] App index of {} not saved: {}", session, e);
    }
}

/// Forgets a session's index (the session was deleted)
pub fn forget(session: &str) {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).remove(session);
    let _ = std::fs::remove_file(path(session));
}

/// The index brought up to `last_seq` by reading only the events after the ones it covers (pages
/// from the end); `None` when that is not possible and the log must be read whole
pub fn catch_up(store: &dyn super::EventStore, session: &str, mut index: AppIndex, last_seq: u64) -> Option<AppIndex> {
    if index.native || last_seq < index.last_seq {
        return None;
    }
    let mut newer: Vec<Event> = Vec::new();
    let mut before = None;
    // Pages back from the end until one reaches the events the index already covers
    if index.last_seq < last_seq {
        loop {
            let page = store.read_page(session, before, 1000).ok()?;
            let Some(first) = page.events.first().map(|e| e.seq) else { break };
            newer.splice(0..0, page.events.into_iter().filter(|e| e.seq > index.last_seq));
            if first <= index.last_seq + 1 || !page.more {
                break;
            }
            before = Some(first);
        }
    }
    index.apply(&newer);
    // A native view can only come back with a log that has no App records, which an index does not cover
    Some(index).filter(|i| i.last_seq == last_seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::store::{EventStore, JsonlStore};

    fn message(id: &str, text: &str) -> Value {
        json!({ "id": id, "sender": "user", "text": text })
    }

    #[test]
    fn test_index_changes_match_fold_changes() {
        let root = std::env::temp_dir().join(format!("cluaiz-app-index-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        store.append("c", vec![NewEvent::new("message", json!({ "pos": 0, "role": "user", "text": "native" }))]).unwrap();
        let calls: Vec<(Vec<Value>, bool)> = vec![
            (vec![message("a", "1"), message("b", "2")], false),
            (vec![message("a", "1"), message("b", "2 edited"), message("c", "3")], false),
            (vec![message("c", "3"), message("a", "1")], true),
            (vec![message("b", "back")], false),
            (vec![message("a", "1"), message("b", "back"), message("c", "3")], true),
            (vec![], true),
            (vec![message("d", "4")], false),
        ];
        let mut index: Option<AppIndex> = None;
        for (wanted, replace) in calls {
            let log = store.read("c").unwrap().events;
            let expected = app_messages::changes_for_log(&log, &wanted, replace).unwrap();
            let got = match index.as_ref().filter(|i| !i.native) {
                Some(i) => i.changes(&wanted, replace).unwrap(),
                None => expected.clone(),
            };
            let kinds = |e: &[NewEvent]| e.iter().map(|e| (e.kind.clone(), e.data.clone())).collect::<Vec<_>>();
            assert_eq!(kinds(&got), kinds(&expected));
            let appended = store.append("c", got).unwrap();
            let mut next = index.take().unwrap_or_else(|| AppIndex::build(&log));
            next.apply(&appended);
            let all = store.read("c").unwrap().events;
            let rebuilt = AppIndex::build(&all);
            assert_eq!(next, rebuilt, "the kept index is the index of the whole log");
            assert_eq!(next.total(), app_messages::fold(&all).len());
            index = Some(next);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_catch_up_reads_only_newer_events() {
        let root = std::env::temp_dir().join(format!("cluaiz-app-index-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        let first: Vec<NewEvent> = (0..2500).map(|i| NewEvent::new(KIND, json!({ "msg_id": format!("m{i}"), "message": message(&format!("m{i}"), "x") }))).collect();
        store.append("c", first).unwrap();
        let index = AppIndex::build(&store.read("c").unwrap().events);
        store.append("c", vec![NewEvent::new("message", json!({ "pos": 0, "role": "assistant", "text": "a chat turn" })), NewEvent::new(DELETED, json!({ "msg_id": "m3" }))]).unwrap();
        let last = store.last_seq("c").unwrap();
        let caught = catch_up(&store, "c", index.clone(), last).unwrap();
        assert_eq!(caught, AppIndex::build(&store.read("c").unwrap().events));
        assert!(catch_up(&store, "c", AppIndex { last_seq: last + 5, ..index }, last).is_none(), "a lower last seq rebuilds");
        let _ = std::fs::remove_dir_all(root);
    }
}
