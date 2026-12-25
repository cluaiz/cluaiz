//! The files a user sent, per chat, so that one list over all chats does not read every log: their
//! name, type, size and where they are, never their content. It is a cache of `app_messages::view`,
//! in RAM and in `<CLUAIZ_HOME>/memory/file_index/<hash of the chat's id>.json`: the log stays the
//! truth, and a list that is missing, damaged or not of the chat's last event is made again.
//!
//! A file whose content is inside its message (a data URL) has the hash of that content as its
//! reference. The message stays as the App wrote it; `content` reads the bytes out of it the first
//! time somebody asks for them.

use super::store::{EventStore, SessionHeader};
use anyhow::{Context, Result};
use base64::Engine as _;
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
    /// The bytes, for `sessions.get_blob`: a kept blob, or the hash of the content in the message
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When the message was sent
    pub date: String,
}

/// Raised when a row says more than before, so that lists on disk are made again
const FORMAT: u32 = 2;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatFiles {
    format: u32,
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

/// The bytes of a data URL
fn decoded(url: &str) -> Option<Vec<u8>> {
    let (head, data) = url.strip_prefix("data:")?.split_once(',')?;
    if head.to_ascii_lowercase().ends_with(";base64") {
        return base64::engine::general_purpose::STANDARD.decode(data.trim()).ok();
    }
    let (mut bytes, mut rest) = (Vec::with_capacity(data.len()), data.as_bytes());
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'%').then(|| after.get(..2).and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok())).flatten();
        bytes.push(code.unwrap_or(first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    Some(bytes)
}

/// The content of each attachment that is inside the message: its preview, or its part for the model
/// when it has no preview, as sound and video. Such a part has no name, so it counts only when every
/// attachment of its kind has one and the size is the same.
fn contents(message: &Value, files: &[Value]) -> Vec<Option<Vec<u8>>> {
    let preview = |file: &Value| file["previewUrl"].as_str().filter(|url| url.starts_with("data:")).map(str::to_string);
    let mut found: Vec<Option<Vec<u8>>> = files.iter().map(|file| decoded(&preview(file)?)).collect();
    for kind in ["audio", "video"] {
        let without: Vec<usize> = (0..files.len())
            .filter(|&at| files[at]["type"].as_str().is_some_and(|t| t.starts_with(kind)) && preview(&files[at]).is_none())
            .filter(|&at| !files[at]["previewUrl"].as_str().is_some_and(|url| url.starts_with("http") || url.starts_with("sha256:")))
            .collect();
        let field = format!("{kind}_url");
        let parts: Vec<&str> = message["parts"].as_array().into_iter().flatten()
            .filter_map(|part| part[&field]["url"].as_str())
            .filter(|url| !files.iter().any(|file| file["previewUrl"].as_str() == Some(url)))
            .collect();
        if parts.len() == without.len() {
            for (at, url) in without.into_iter().zip(parts) {
                found[at] = decoded(url).filter(|bytes| files[at]["size"].as_f64() == Some(bytes.len() as f64));
            }
        }
    }
    found
}

/// The files of the user's messages as the chat shows them now: an edited message has its new files,
/// a deleted one has none. `keep` gets the content of those that have it in their message.
fn build(store: &dyn EventStore, header: &SessionHeader, keep: &mut dyn FnMut(&str, Vec<u8>)) -> Result<ChatFiles> {
    let events = store.read(&header.id)?.events;
    let mut files = Vec::new();
    for message in super::app_messages::view(&events) {
        if message.get("sender").or_else(|| message.get("role")).and_then(Value::as_str) != Some("user") {
            continue;
        }
        let sent = message["attachments"].as_array().map_or(&[][..], Vec::as_slice);
        for (file, content) in sent.iter().zip(contents(&message, sent)) {
            let text = |field: &str| file.get(field).and_then(Value::as_str).unwrap_or_default();
            // A preview is the content itself (a data URL), a kept blob, or an address; only the last two are places
            let place = Some(text("previewUrl")).filter(|place| place.len() <= MAX_TEXT);
            let kept = place.filter(|place| place.starts_with("sha256:")).map(str::to_string);
            let reference = kept.or_else(|| {
                let content = content?;
                let (reference, _) = super::backends::blob_reference(&content);
                keep(&reference, content);
                Some(reference)
            });
            files.push(SentFile {
                message_id: message["id"].as_str().unwrap_or_default().to_string(),
                name: cut(text("name")),
                kind: if text("type").starts_with("data:") { String::new() } else { cut(text("type")) },
                size: file["size"].as_f64().unwrap_or_default() as u64,
                reference,
                // A query can hold the token of a signed address
                url: place.filter(|place| place.starts_with("https://") || place.starts_with("http://")).map(|place| place.split(['?', '#']).next().unwrap_or_default().to_string()),
                date: sent_at(&message, header),
            });
        }
    }
    Ok(ChatFiles { format: FORMAT, last_seq: events.iter().map(|e| e.seq).max().unwrap_or(0), files })
}

/// The content of a listed file that is only inside its message. The log is read once for all files
/// of the chat: each content is then a file in the chat's folder, which is deleted with the chat.
/// None: no file of the chat as it is now has this reference.
pub fn content(session: &str, reference: &str) -> Result<Option<Vec<u8>>> {
    // One at a time: a page of pictures asks for all of them at once, and each log can be large
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let folder = super::JsonlStore::new(super::memory_root());
    let store = super::store_for(session);
    let Some(header) = store.header(session)? else { return Ok(None) };
    let (lists, _) = of(std::slice::from_ref(&header), Duration::ZERO);
    if !lists.iter().any(|(_, list)| list.files.iter().any(|file| file.reference.as_deref() == Some(reference))) {
        return Ok(None);
    }
    if let Ok(bytes) = folder.get_blob(session, reference) {
        return Ok(Some(bytes));
    }
    let mut wanted = None;
    build(&*store, &header, &mut |found, bytes| {
        if let Err(error) = folder.put_blob(session, &bytes) {
            tracing::warn!("The content of a file of chat {session} was not kept: {error:#}");
        }
        if found == reference {
            wanted = Some(bytes);
        }
    })
    .context("the chat of the file")?;
    Ok(wanted)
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
    let list: ChatFiles = serde_json::from_slice(&std::fs::read(folder().join(file_name(session))).ok()?).ok()?;
    (list.format == FORMAT).then_some(list)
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
            let list = Arc::new(build(&*store, chat, &mut |_, _| {})?);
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
