//! Saved agent conversations. Each conversation is a chat in the Engine's chat store, like a chat of
//! the App: its messages are `app.message` events (`cluaiz_agents::memory::app_messages`), its header
//! names it (`app.source: "cli"`, the working folder, the model, the session id), and its file
//! checkpoints are in the chat's own folder (`<home>/memory/sessions/<session>/checkpoints/`). So
//! `--continue` and `--resume` pick a conversation up again, and the chat lists, search and storage
//! rules cover agent conversations too. Only text is kept: an attachment is saved as a short note.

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

/// Where the checkpoints of session `id` are saved (agent/checkpoints.rs): in its chat's folder
pub fn checkpoints_dir(folder: &Path, id: &str) -> PathBuf {
    cluaiz_core::EnvironmentManager::current().session_dir(&chat_of(folder, id)).join("checkpoints")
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
    store.append(&chat, app_messages::with_authors(changes, cluaiz_agents::memory::directory::LOCAL_USER, &saved.model))?;
    store.sync(&chat)?;
    let app = json!({ "source": "cli", "folder": saved.folder, "folder_key": folder_key(Path::new(&saved.folder)), "model": saved.model, "session": saved.id });
    let header = store.header(&chat)?;
    let title = header.as_ref().and_then(|h| h.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| saved.title.clone());
    store.set_header(&chat, HeaderChange { title: Some(Some(title)), app: Some(Some(app)), ..Default::default() })?;
    Ok(())
}

pub fn save(folder: &Path, id: &str, model: &str, history: &[ChatMessage<Vec<PreparedPart>>]) -> std::io::Result<()> {
    let messages: Vec<SavedMessage> = history.iter().map(|m| SavedMessage { role: m.role.clone(), text: text_of(m) }).collect();
    let title = messages.iter().find(|m| m.role == "user").map(|m| m.text.lines().next().unwrap_or_default().chars().take(60).collect()).unwrap_or_default();
    // Without the `\\?\` prefix a canonical Windows path carries
    let shown = folder.display().to_string();
    let shown = shown.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(shown);
    let saved = Saved { id: id.to_owned(), folder: shown, model: model.to_owned(), updated: String::new(), title, messages };
    write(&saved).map_err(std::io::Error::other)
}

/// A saved conversation from the chat store
fn read(chat: &str, header: &cluaiz_agents::memory::SessionHeader) -> Option<Saved> {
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
    let key = folder_key(folder);
    let mut all: Vec<Saved> = cluaiz_agents::memory::all_sessions(None)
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
