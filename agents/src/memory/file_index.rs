//! The files a user sent, per chat, so that one list over all chats does not read every log: their
//! name, type, size and where they are, never their content. It is a cache of `app_messages::view`,
//! in RAM and in `<CLUAIZ_HOME>/memory/file_index/<hash of the chat's id>.json`: the log stays the
//! truth, and a list that is missing, damaged or not of the chat's last event is made again.

use super::store::{EventStore, SessionHeader};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Longest name, type and address kept: they come from the client
const MAX_TEXT: usize = 300;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentFile {
    pub message_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: u64,
    /// The bytes, for `sessions.get_blob`
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When the message was sent
    pub date: String,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatFiles {
    /// The last event of the chat this list knows
    last_seq: u64,
    pub files: Vec<SentFile>,
}

struct Kept {
    list: Arc<ChatFiles>,
    /// The call that last compared it with its chat; the ones not compared for longest go first
    looked: u64,
}

static KEPT: LazyLock<Mutex<HashMap<String, Kept>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static CALLS: AtomicU64 = AtomicU64::new(0);

fn kept() -> MutexGuard<'static, HashMap<String, Kept>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

fn folder() -> PathBuf {
    super::memory_root().join("file_index")
}

/// Not the id itself: an id can be a path of folders (`<chat>/agents/<agent>`)
fn file_name(session: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}.json", Sha256::digest(session.as_bytes()))
}

/// Whether the list is the one of the chat as it is now. The header alone does not tell: it follows
/// the events (`EventStore::sync`), so it stays behind when the Engine stops between the two. The
/// store alone does not either: with plain files it does not see what another Engine wrote.
fn is_current(store: &dyn EventStore, header: &SessionHeader, list: &ChatFiles) -> Result<bool> {
    Ok(list.last_seq == store.last_seq(&header.id)?.max(header.last_seq))
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

fn sent_at(message: &Value, header: &SessionHeader) -> String {
    let date = &message["date"];
    let at = date.as_i64().and_then(chrono::DateTime::from_timestamp_millis).or_else(|| Some(chrono::DateTime::parse_from_rfc3339(date.as_str()?).ok()?.to_utc()));
    at.map_or_else(|| header.created.clone(), |at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// The files of the user's messages as the chat shows them now: an edited message has its new files,
/// a deleted one has none
fn build(store: &dyn EventStore, header: &SessionHeader) -> Result<ChatFiles> {
    let events = store.read(&header.id)?.events;
    let mut files = Vec::new();
    for message in super::app_messages::view(&events) {
        if message.get("sender").or_else(|| message.get("role")).and_then(Value::as_str) != Some("user") {
            continue;
        }
        for file in message["attachments"].as_array().into_iter().flatten() {
            let text = |field: &str| file.get(field).and_then(Value::as_str).unwrap_or_default();
            // A preview is the content itself (a data URL), a kept blob, or an address; only the last two are places
            let place = Some(text("previewUrl")).filter(|place| place.len() <= MAX_TEXT);
            files.push(SentFile {
                message_id: message["id"].as_str().unwrap_or_default().to_string(),
                name: cut(text("name")),
                kind: if text("type").starts_with("data:") { String::new() } else { cut(text("type")) },
                size: file["size"].as_f64().unwrap_or_default() as u64,
                reference: place.filter(|place| place.starts_with("sha256:")).map(str::to_string),
                // A query can hold the token of a signed address
                url: place.filter(|place| place.starts_with("https://") || place.starts_with("http://")).map(|place| place.split(['?', '#']).next().unwrap_or_default().to_string()),
                date: sent_at(&message, header),
            });
        }
    }
    Ok(ChatFiles { last_seq: events.iter().map(|e| e.seq).max().unwrap_or(0), files })
}

/// Written in place: a list cut short is a damaged one, which is made again
fn save(session: &str, list: &ChatFiles) {
    let _one_writer = kept();
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(folder())?;
        std::fs::write(folder().join(file_name(session)), serde_json::to_vec(list)?)
    };
    if let Err(error) = write() {
        tracing::warn!("The list of files of a chat was not saved: {error}");
    }
}

fn load(session: &str) -> Option<ChatFiles> {
    serde_json::from_slice(&std::fs::read(folder().join(file_name(session))).ok()?).ok()
}

/// The lists of these chats, and whether some are not made yet. Works for about `budget`, then
/// answers with what there is; the next call goes on. One very long chat can take longer.
pub fn of(chats: &[SessionHeader], budget: Duration) -> (Vec<(String, Arc<ChatFiles>)>, bool) {
    let started = Instant::now();
    let call = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
    let mut waiting: Vec<(u64, &SessionHeader)> = {
        let kept = kept();
        let looked = |chat: &SessionHeader| kept.get(&chat.id).filter(|k| k.list.last_seq >= chat.last_seq).map_or(0, |k| k.looked);
        chats.iter().map(|chat| (looked(chat), chat)).collect()
    };
    waiting.sort_by_key(|(looked, _)| *looked);
    let (mut lists, mut building) = (Vec::new(), false);
    for (_, chat) in waiting {
        let known = kept().get(&chat.id).map(|k| k.list.clone());
        // At least one per call, so that every call gets further
        if started.elapsed() >= budget && !lists.is_empty() {
            // Out of time to ask its store. What the header confirms is shown; an older list may name
            // a file that was removed, so it is not
            match known.filter(|list| list.last_seq == chat.last_seq) {
                Some(list) => lists.push((chat.id.clone(), list)),
                None => building = true,
            }
            continue;
        }
        let store = super::store_for(&chat.id);
        let list = (|| -> Result<Arc<ChatFiles>> {
            if let Some(list) = known.or_else(|| load(&chat.id).map(Arc::new)) {
                if is_current(&*store, chat, &list)? {
                    return Ok(list);
                }
            }
            let list = Arc::new(build(&*store, chat)?);
            save(&chat.id, &list);
            Ok(list)
        })();
        match list {
            Ok(list) => {
                kept().insert(chat.id.clone(), Kept { list: list.clone(), looked: call });
                lists.push((chat.id.clone(), list));
            }
            Err(error) => tracing::warn!("The files of chat {} are not listed: {error:#}", chat.id),
        }
    }
    (lists, building)
}

/// Forgets a deleted chat
pub fn forget(session: &str) {
    kept().remove(session);
    let _ = std::fs::remove_file(folder().join(file_name(session)));
}

/// Forgets every chat that is not among `all` chats of the stores: one that another Engine deleted
pub fn keep_only(all: &[SessionHeader]) {
    let ids: HashSet<&str> = all.iter().map(|chat| chat.id.as_str()).collect();
    kept().retain(|id, _| ids.contains(id.as_str()));
    let names: HashSet<String> = all.iter().map(|chat| file_name(&chat.id)).collect();
    for entry in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !names.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[path = "test_file_index.rs"]
mod tests;
