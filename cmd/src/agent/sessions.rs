//! Saved agent conversations. Each conversation is a chat in the Engine's chat store, like a chat of
//! the App: its messages are `app.message` events (`cluaiz_agents::memory::app_messages`), its header
//! names it (`app.source: "cli"`, the working folder, the model, the session id), and its file
//! checkpoints are in the chat's own folder (`<home>/memory/sessions/<session>/checkpoints/`). So
//! `--continue` and `--resume` pick a conversation up again, and the chat lists, search and storage
//! rules cover agent conversations too. Only text is kept: an attachment is saved as a short note.
//!
//! Like an App chat, a request's tool steps are logged in the session as `tool_call` / `tool_result`
//! events (the Chat Map reads them; secrets in the arguments are taken out), written by the main
//! agent with the model. Each generation, tool step, file a step names and `git commit` / `git push`
//! a command step made is one activity line (`cluaiz_agents::memory::activity`): numbers and names,
//! never the text.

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

/// One tool step of a request: the tool, its call as the model wrote it, and the result
pub struct Step {
    pub name: String,
    pub call: String,
    pub result: String,
}

fn activity_line(chat: &str, model: &str, extra: Value) -> Value {
    let mut line = json!({ "session": chat, "agent": "main", "model": model });
    if let (Some(line), Value::Object(extra)) = (line.as_object_mut(), extra) {
        line.extend(extra);
    }
    line
}

/// One generation: its tokens and time, local or through a provider
pub fn record_model_call(folder: &Path, id: &str, model: &str, local: bool, input: u64, output: u64, ms: u64) {
    let chat = chat_of(folder, id);
    let line = json!({ "kind": "model_call", "where": if local { "local" } else { "cloud" }, "input_tokens": input, "output_tokens": output, "ms": ms });
    cluaiz_agents::memory::activity::record(activity_line(&chat, model, line));
}

/// Logs the request's tool steps in the session and in the activity
pub fn record_steps(folder: &Path, id: &str, model: &str, steps: &[Step]) {
    use cluaiz_agents::memory::{activity, events, records, NewEvent};
    if steps.is_empty() {
        return;
    }
    let chat = chat_of(folder, id);
    let author = events::agent_author("main", model);
    let mut logged = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let failed = step.result.trim_start().starts_with("Error");
        let args = records::call_json(&step.call).and_then(|c| c.get("arguments").cloned()).unwrap_or(Value::Null);
        let files = records::files_touched(&args);
        logged.push(NewEvent::new("tool_call", json!({ "step": index, "tool": step.name, "call": records::redact_call(&step.call), "files": files })).by(author.clone()));
        logged.push(NewEvent::new("tool_result", json!({ "step": index, "tool": step.name, "result": step.result })).by(author.clone()));
        activity::record(activity_line(&chat, model, json!({ "kind": "tool_call", "tool": step.name, "status": if failed { "error" } else { "ok" } })));
        for path in &files {
            activity::record(activity_line(&chat, model, json!({ "kind": "file_change", "tool": step.name, "path": path })));
        }
        let commands = args.get("command").and_then(Value::as_str).map(activity::git_commands).unwrap_or_default();
        for command in commands.into_iter().filter(|_| !failed) {
            activity::record(activity_line(&chat, model, json!({ "kind": "command", "tool": step.name, "command": command })));
        }
    }
    let store = store_for(&chat);
    if let Err(error) = store.append(&chat, logged).and_then(|_| store.sync(&chat)) {
        tracing::warn!("⚠️ [Agent] The tool steps of session {} were not logged: {:#}", chat, error);
    }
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
