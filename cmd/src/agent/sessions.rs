//! Saved agent conversations. Each conversation is a chat in the Engine's chat store, like a chat of
//! the App: its messages are `app.message` events (`cluaiz_agents::memory::app_messages`), its header
//! names it (`app.source: "cli"`, the working folder, the model, the session id), and its file
//! checkpoints are in the chat's own folder (`<home>/memory/chats/<chat>/checkpoints/`). So
//! `--continue` and `--resume` pick a conversation up again, and the chat lists, search and storage
//! rules cover agent conversations too. Only text is kept: an attachment is saved as a short note.
//!
//! Conversations saved by older versions (`<home>/sessions/<folder>-<hash>/<id>.json`) are moved
//! into the chat store the first time sessions are read; the old file goes once its chat is written.

use std::path::{Path, PathBuf};

use cluaiz_agents::memory::{app_messages, store_for, HeaderChange};
use cluaiz_core::{media::PreparedPart, ChatMessage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub folder: String,
    pub model: String,
    pub updated: String,
    /// The first request, shortened: how the session is shown in a list
    pub title: String,
    pub messages: Vec<SavedMessage>,
}

#[derive(Serialize, Deserialize)]
pub struct SavedMessage {
    pub role: String,
    pub text: String,
}

/// How a working folder is compared: case and separators do not matter
fn folder_key(folder: &Path) -> String {
    folder.to_string_lossy().trim_start_matches(r"\\?\").trim_end_matches(['/', '\\']).replace('\\', "/").to_lowercase()
}

/// The chat id of session `id` in `folder`: named like an App chat (`chat_<date>_<time>_<hash>`), with
/// a short hash of the folder (two folders may start a session in the same second)
fn chat_of(folder: &Path, id: &str) -> String {
    let hash = folder_key(folder).bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("chat_{}_{:04x}", id.replace('-', "_"), (hash ^ (hash >> 32)) as u16)
}

/// The id older versions gave the chat of a session (`agent-<id>-<hash>`)
fn old_chat_of(folder: &Path, id: &str) -> String {
    let hash = folder_key(folder).bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("agent-{id}-{:08x}", hash as u32)
}

/// Where the checkpoints of session `id` are saved (agent/checkpoints.rs): in its chat's folder
pub fn checkpoints_dir(folder: &Path, id: &str) -> PathBuf {
    cluaiz_core::EnvironmentManager::current().chat_dir(&chat_of(folder, id)).join("checkpoints")
}

/// A new session id: the start time, sortable
pub fn new_id() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn text_of(message: &ChatMessage<Vec<PreparedPart>>) -> String {
    message
        .content
        .iter()
        .map(|part| match part {
            PreparedPart::Text { text } => text.as_str(),
            _ => "[attachment not saved]",
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes a saved conversation into the chat store: only new and changed messages become events
fn write(saved: &Saved) -> anyhow::Result<()> {
    let chat = chat_of(Path::new(&saved.folder), &saved.id);
    let store = store_for(&chat);
    let wanted: Vec<Value> = saved.messages.iter().enumerate().map(|(i, m)| json!({ "id": format!("m{i}"), "role": m.role, "text": m.text })).collect();
    let current = app_messages::fold(&store.read_shared(&chat)?.events);
    let changes = app_messages::changes(&current, &wanted, true).map_err(anyhow::Error::msg)?;
    store.append(&chat, changes)?;
    store.sync(&chat)?;
    let app = json!({ "source": "cli", "folder": saved.folder, "folder_key": folder_key(Path::new(&saved.folder)), "model": saved.model, "session": saved.id });
    let header = store.header(&chat)?;
    let title = header.as_ref().and_then(|h| h.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| saved.title.clone());
    store.set_header(&chat, HeaderChange { title: Some(Some(title)), app: Some(Some(app)), ..Default::default() })?;
    Ok(())
}

pub fn save(folder: &Path, id: &str, model: &str, history: &[ChatMessage<Vec<PreparedPart>>]) -> std::io::Result<()> {
    migrate_old();
    let messages: Vec<SavedMessage> = history.iter().map(|m| SavedMessage { role: m.role.clone(), text: text_of(m) }).collect();
    let title = messages.iter().find(|m| m.role == "user").map(|m| m.text.lines().next().unwrap_or_default().chars().take(60).collect()).unwrap_or_default();
    // Without the `\\?\` prefix a canonical Windows path carries
    let shown = folder.display().to_string();
    let shown = shown.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(shown);
    let saved = Saved { id: id.to_owned(), folder: shown, model: model.to_owned(), updated: String::new(), title, messages };
    write(&saved).map_err(std::io::Error::other)
}

/// A saved conversation from the chat store
fn read(chat: &str, header: &cluaiz_agents::memory::ChatHeader) -> Option<Saved> {
    let app = header.app.as_ref()?;
    let store = store_for(chat);
    let messages = app_messages::fold(&store.read_shared(chat).ok()?.events)
        .iter()
        .map(|m| SavedMessage { role: m["role"].as_str().unwrap_or("user").to_string(), text: m["text"].as_str().unwrap_or_default().to_string() })
        .collect();
    let updated = chrono::DateTime::parse_from_rfc3339(&header.updated).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    Some(Saved {
        id: app["session"].as_str()?.to_string(),
        folder: app["folder"].as_str().unwrap_or_default().trim_start_matches(r"\\?\").to_string(),
        model: app["model"].as_str().unwrap_or_default().to_string(),
        updated,
        title: header.title.clone().unwrap_or_default(),
        messages,
    })
}

/// The sessions of this folder, newest first
pub fn list(folder: &Path) -> Vec<Saved> {
    migrate_old();
    let key = folder_key(folder);
    let mut all: Vec<Saved> = cluaiz_agents::memory::all_chats(None)
        .iter()
        .filter(|h| h.app.as_ref().is_some_and(|a| matches!(a["source"].as_str(), Some("cli" | "agent")) && a["folder_key"] == key.as_str()))
        .filter_map(|h| read(&h.id, h))
        .collect();
    all.sort_by(|a, b| b.id.cmp(&a.id));
    all
}

/// `id`, or the newest session of the folder when `id` is None
pub fn load(folder: &Path, id: Option<&str>) -> Option<Saved> {
    list(folder).into_iter().find(|saved| id.is_none_or(|id| saved.id == id))
}

pub fn history(saved: &Saved) -> Vec<ChatMessage<Vec<PreparedPart>>> {
    saved
        .messages
        .iter()
        .map(|m| ChatMessage { role: m.role.clone(), content: vec![PreparedPart::Text { text: m.text.clone() }] })
        .collect()
}

/// Moves conversations of older versions (`<home>/sessions/`) into the chat store, and renames
/// chats named `agent-<id>-<hash>` to the App's chat names, once per process
fn migrate_old() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        rename_agent_chats();
        let root = cluaiz_core::EnvironmentManager::current().config_dir().with_file_name("sessions");
        let Ok(folders) = std::fs::read_dir(&root) else { return };
        let mut moved = 0;
        for dir in folders.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            for file in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()) {
                if file.extension().is_none_or(|x| x != "json") {
                    continue;
                }
                let Some(saved) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Saved>(&t).ok()) else { continue };
                let chat = chat_of(Path::new(&saved.folder), &saved.id);
                if let Err(e) = write(&saved) {
                    tracing::warn!("⚠️ [Agent] Session {} not moved into the chat store: {:#}", file.display(), e);
                    continue;
                }
                // The time it was saved, not the time it was moved
                if let Ok(Some(mut header)) = store_for(&chat).header(&chat) {
                    if let Ok(time) = chrono::NaiveDateTime::parse_from_str(&saved.updated, "%Y-%m-%d %H:%M") {
                        if let Some(local) = time.and_local_timezone(chrono::Local).single() {
                            header.updated = local.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                            let _ = store_for(&chat).put_header(&header);
                        }
                    }
                }
                let old_checkpoints = file.with_extension("checkpoints");
                if old_checkpoints.is_dir() {
                    let target = checkpoints_dir(Path::new(&saved.folder), &saved.id);
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if !target.exists() && std::fs::rename(&old_checkpoints, &target).is_err() {
                        continue;
                    }
                }
                if std::fs::remove_file(&file).is_ok() {
                    moved += 1;
                }
            }
            let _ = std::fs::remove_dir(&dir);
        }
        let _ = std::fs::remove_dir(&root);
        if moved > 0 {
            tracing::info!("💬 [Agent] Moved {} saved conversation(s) into the chat store", moved);
        }
    });
}

/// Renames chat folders `agent-<id>-<hash>` (a version of 2026-12-03) to `chat_<date>_<time>_<hash>`:
/// the folder, the chat id in its events and its header. Only plain folders (no closed segments).
fn rename_agent_chats() {
    let root = cluaiz_agents::memory::memory_root().join("chats");
    let Ok(entries) = std::fs::read_dir(&root) else { return };
    let mut renamed = 0;
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let old = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !old.starts_with("agent-") {
            continue;
        }
        let Some(mut header) = std::fs::read(dir.join("chat.json")).ok().and_then(|b| serde_json::from_slice::<cluaiz_agents::memory::ChatHeader>(&b).ok()) else { continue };
        let Some(app) = header.app.clone() else { continue };
        let (Some(folder), Some(session)) = (app["folder"].as_str(), app["session"].as_str()) else { continue };
        if old_chat_of(Path::new(folder), session) != old {
            continue;
        }
        let new = chat_of(Path::new(folder), session);
        let target = root.join(&new);
        let has_closed = std::fs::read_dir(&dir).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".zst"));
        if target.exists() || has_closed {
            continue;
        }
        let events = std::fs::read_to_string(dir.join("events.jsonl")).unwrap_or_default();
        let mut lines = Vec::new();
        for line in events.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(mut event) = serde_json::from_str::<Value>(line) else { continue };
            event["chat"] = json!(new);
            lines.push(event.to_string());
        }
        header.id = new.clone();
        let mut app = app;
        app["source"] = json!("cli");
        header.app = Some(app);
        let written = std::fs::write(dir.join("events.jsonl"), lines.join("\n") + "\n")
            .and_then(|_| std::fs::write(dir.join("chat.json"), serde_json::to_vec_pretty(&header).unwrap_or_default()))
            .and_then(|_| std::fs::rename(&dir, &target));
        match written {
            Ok(()) => renamed += 1,
            Err(e) => tracing::warn!("⚠️ [Agent] Chat {} not renamed: {}", old, e),
        }
    }
    if renamed > 0 {
        tracing::info!("💬 [Agent] Renamed {} agent conversation(s) to chat names", renamed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_ids_differ_by_folder_and_spelling_does_not_matter() {
        assert_eq!(chat_of(Path::new("C:\\Work\\App"), "1"), chat_of(Path::new("c:/work/app/"), "1"));
        assert_ne!(chat_of(Path::new("C:\\Work\\App"), "1"), chat_of(Path::new("C:\\Work\\Web"), "1"));
        let id = chat_of(Path::new("C:\\Work\\App"), "20261031-120000");
        assert!(id.starts_with("chat_20261031_120000_") && id.len() == "chat_20261031_120000_abcd".len(), "{id}");
    }
}
