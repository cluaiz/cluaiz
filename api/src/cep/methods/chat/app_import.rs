//! Import of the App's old chats into the Engine's chat stores. The App used to keep each chat as
//! files in `data/chats/<chat id>/` (`messages.jsonl`, one message object per line; `meta.json`)
//! with a list in `data/chats/sessions_index.json`; the chat now lives only in the Engine. The
//! import reads those files and never changes them.
//!
//! Per chat it writes:
//! - `app.message` events: each message object whole, as the App shows it (`memory.messages`);
//! - `message` / `tool_call` / `tool_result` events for recall and the Chat Map, when the chat has
//!   none yet (a chat the Engine already logged keeps its log);
//! - the header: title, project, times, and the App's own fields (pinned, tags, model, …).
//!
//! Folders: `%APPDATA%\cluaiz\data[\chats]`, `~/.cluaiz/data/chats`, `<CLUAIZ_HOME>/data/chats`,
//! `<CLUAIZ_HOME>/workspace/data/chats`, and any `roots` the caller adds. A chat found in several
//! folders is taken from the one with the most messages. Running it again adds nothing twice: each
//! imported message carries the event id `import:<message id>`, and a chat whose App view is
//! already there is skipped. A chat only listed in the index, whose messages are in no folder, is
//! not imported (`skipped: no messages found`).

use cluaiz_agents::memory::transcript::message_key;
use cluaiz_agents::memory::{app_messages, ChatHeader, NewEvent};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The App's chat folders that exist
fn app_roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(config) = dirs::config_dir() {
        roots.push(config.join("cluaiz").join("data").join("chats"));
        roots.push(config.join("cluaiz").join("data"));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".cluaiz").join("data").join("chats"));
    }
    let cluaiz = cluaiz_core::EnvironmentManager::current().global_dir;
    roots.push(cluaiz.join("data").join("chats"));
    roots.push(cluaiz.join("workspace").join("data").join("chats"));
    roots.extend(extra.iter().cloned());
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots.into_iter().filter(|r| r.is_dir()) {
        let canonical = root.canonicalize().unwrap_or_else(|_| root.clone());
        if !seen.iter().any(|s| s.canonicalize().unwrap_or_else(|_| s.clone()) == canonical) {
            seen.push(root);
        }
    }
    seen
}

/// One chat as the App kept it
struct AppChat {
    id: String,
    folder: Option<PathBuf>,
    messages: Vec<Value>,
    meta: Map<String, Value>,
}

fn read_messages(folder: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(folder.join("messages.jsonl")).unwrap_or_default();
    // A line cut by a crash is skipped, as the App did
    text.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|m| m.get("id").and_then(Value::as_str).is_some()).collect()
}

/// Every App chat in the roots: folders with messages or a meta.json, and index entries
fn app_chats(roots: &[PathBuf], only: Option<&str>) -> Vec<AppChat> {
    let mut chats: BTreeMap<String, AppChat> = BTreeMap::new();
    for root in roots {
        // The index: titles and flags of chats (some without a folder)
        if let Some(index) = std::fs::read(root.join("sessions_index.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            for entry in index.get("sessions").and_then(Value::as_array).into_iter().flatten() {
                let (Some(id), Some(map)) = (entry.get("id").and_then(Value::as_str), entry.as_object()) else { continue };
                let chat = chats.entry(id.to_string()).or_insert_with(|| AppChat { id: id.to_string(), folder: None, messages: Vec::new(), meta: Map::new() });
                for (k, v) in map {
                    chat.meta.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let folder = entry.path();
            if !folder.is_dir() || !(folder.join("messages.jsonl").is_file() || folder.join("meta.json").is_file()) {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            let messages = read_messages(&folder);
            let meta: Map<String, Value> = std::fs::read(folder.join("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let chat = chats.entry(id.clone()).or_insert_with(|| AppChat { id, folder: None, messages: Vec::new(), meta: Map::new() });
            if chat.folder.is_none() || messages.len() > chat.messages.len() {
                chat.folder = Some(folder);
                chat.messages = messages;
            }
            // meta.json is newer than the index entry
            for (k, v) in meta {
                chat.meta.insert(k, v);
            }
        }
    }
    chats.into_values().filter(|c| only.is_none_or(|id| id == c.id)).collect()
}

fn rfc3339(ms: Option<i64>) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms?).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Engine `message` / tool events of the App's messages (for recall and the Chat Map)
fn engine_events(messages: &[Value]) -> (Vec<NewEvent>, usize) {
    let mut events = Vec::new();
    let mut tools = 0;
    for (pos, message) in messages.iter().enumerate() {
        let role = message.get("sender").and_then(Value::as_str).unwrap_or("user").to_lowercase();
        let body = message.get("text").and_then(Value::as_str).unwrap_or_default();
        let at = rfc3339(message.get("date").and_then(Value::as_i64));
        let id = message.get("id").and_then(Value::as_str);
        // Tool steps were made while answering: they come before the answer
        for call in message.get("toolCalls").and_then(Value::as_array).into_iter().flatten() {
            let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
            let args = call.get("arguments").map(cluaiz_agents::memory::records::redact);
            let files = args.as_ref().map(cluaiz_agents::memory::records::files_touched).unwrap_or_default();
            let mut call_event = NewEvent::new("tool_call", json!({ "tool": name, "args": args, "files": files, "source": "app-import" }));
            call_event.ts = at.clone();
            let mut result_event = NewEvent::new(
                "tool_result",
                json!({ "tool": name, "status": call.get("status"), "result": call.get("result").map(|r| r.as_str().map(str::to_string).unwrap_or_else(|| r.to_string())), "source": "app-import" }),
            );
            result_event.ts = at.clone();
            events.push(call_event);
            events.push(result_event);
            tools += 1;
        }
        let mut data = json!({ "role": role, "text": body, "pos": pos, "key": message_key(&role, body, id), "source": "app-import" });
        if let Some(id) = id {
            data["msg_id"] = json!(id);
        }
        let mut event = NewEvent::new("message", data);
        event.ts = at;
        events.push(event);
    }
    (events, tools)
}

/// The header of an App chat: title, project, times and the App's own fields
fn header_of(chat: &AppChat, last_seq: u64) -> ChatHeader {
    let meta = &chat.meta;
    let created = rfc3339(meta.get("createdAt").and_then(Value::as_i64)).unwrap_or_default();
    let updated = rfc3339(meta.get("updatedAt").and_then(Value::as_i64)).unwrap_or_else(|| created.clone());
    let mut app = Map::new();
    for (key, value) in meta {
        if !matches!(key.as_str(), "id" | "title" | "createdAt" | "updatedAt" | "projectId" | "messageCount" | "lastMessagePreview") {
            app.insert(key.clone(), value.clone());
        }
    }
    app.entry("source").or_insert_with(|| json!("app"));
    ChatHeader {
        id: chat.id.clone(),
        title: meta.get("title").and_then(Value::as_str).map(str::to_string),
        project_id: meta.get("projectId").and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_string),
        created,
        updated,
        last_seq,
        app: Some(Value::Object(app)),
    }
}

fn import_one(chat: &AppChat, dry_run: bool) -> anyhow::Result<Value> {
    let store = cluaiz_agents::memory::store_for(&chat.id);
    let log = store.read(&chat.id)?;
    let has_view = log.events.iter().any(|e| e.kind == app_messages::KIND);
    let has_engine_log = log.events.iter().any(|e| e.kind == "message");
    let (engine, tools) = if has_engine_log { (Vec::new(), 0) } else { engine_events(&chat.messages) };
    let view: Vec<NewEvent> = if has_view {
        Vec::new()
    } else {
        chat.messages
            .iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?;
                let mut event = NewEvent::new(app_messages::KIND, json!({ "msg_id": id, "message": m }));
                event.ts = rfc3339(m.get("date").and_then(Value::as_i64));
                let client_id = format!("import:{id}");
                Some(if cluaiz_agents::memory::events::valid_client_id(&client_id) { event.with_id(client_id) } else { event })
            })
            .collect()
    };
    let status = if chat.messages.is_empty() && log.events.is_empty() {
        // Only a line in the App's list, its messages are nowhere: an empty chat would only clutter
        "skipped: no messages found"
    } else if (has_view || chat.messages.is_empty()) && store.header(&chat.id)?.is_some() {
        "skipped: already in the Engine"
    } else if dry_run {
        "dry run"
    } else {
        store.append(&chat.id, engine.clone())?;
        store.append(&chat.id, view.clone())?;
        store.sync(&chat.id)?;
        let mut header = header_of(chat, store.last_seq(&chat.id)?);
        // A header the Engine already has keeps what it knows; the App's title and fields fill gaps
        if let Some(old) = store.header(&chat.id)? {
            header.title = old.title.or(header.title);
            header.project_id = old.project_id.or(header.project_id);
            header.app = old.app.or(header.app);
            if !old.created.is_empty() {
                header.created = old.created;
            }
            header.updated = header.updated.max(old.updated);
        }
        store.put_header(&header)?;
        if let Some(project) = &header.project_id {
            cluaiz_agents::memory::backends::config::set_route(&chat.id, Some(project))?;
        }
        "imported"
    };
    Ok(json!({ "chat_id": chat.id, "from": chat.folder, "messages": chat.messages.len(), "tool_calls": tools, "view_events": view.len(), "engine_events": engine.len(), "status": status }))
}

/// Imports App chats (read-only) into the Engine; `chat_id` = one chat, `None` = all. Reports
/// progress per chat.
pub fn import(chat_id: Option<&str>, dry_run: bool, extra_roots: &[PathBuf], task: &cluaiz_cep::TaskHandle) -> Value {
    let roots = app_roots(extra_roots);
    let chats = app_chats(&roots, chat_id);
    let mut rows = Vec::new();
    for (done, chat) in chats.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        let row = import_one(chat, dry_run).unwrap_or_else(|e| {
            tracing::warn!("⚠️ [Memory] Import of {} failed: {:#}", chat.id, e);
            json!({ "chat_id": chat.id, "from": chat.folder, "status": "failed", "error": format!("{e:#}") })
        });
        task.event(row.clone());
        task.progress(cluaiz_cep::Progress { done: done as u64 + 1, total: Some(chats.len() as u64), unit: Some("chats".into()), message: None });
        rows.push(row);
    }
    json!({ "roots": roots, "chats": rows })
}
