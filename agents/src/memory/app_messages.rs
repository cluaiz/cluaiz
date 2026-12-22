//! The App's view of a session, kept in the session's own event log: each message object as the App
//! shows it (attachments, tool steps, thinking, reactions, telemetry), so the session lives in one
//! place for the Engine and the App. A change is a new event; nothing is rewritten.
//!
//! - `app.message` `{msg_id, message}`: a message, or its newer version (same `msg_id`)
//! - `app.message.deleted` `{msg_id}`: the message is gone from the App's view
//!
//! The Engine's `message` events supply the initial App view for native sessions.
//! Once the App writes its first edit, the App records own that view.

use super::events::{Event, NewEvent};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const KIND: &str = "app.message";
pub const DELETED: &str = "app.message.deleted";

/// Native conversations can predate App message records. Once the App writes its
/// view, its records (including deletions) determine what the App displays.
pub fn native_messages(events: &[Event]) -> Option<Vec<Value>> {
    if events.iter().any(|event| matches!(event.kind.as_str(), KIND | DELETED)) {
        return None;
    }
    let transcript = super::transcript::transcript(events);
    let by_id: HashMap<_, _> = events.iter().map(|event| (event.id.as_str(), event)).collect();
    Some(transcript.into_iter().filter_map(|(position, message)| {
        let event = by_id.get(message.event_id.as_str())?;
        let attachments = event.data.get("attachments").and_then(Value::as_array).filter(|list| !list.is_empty());
        // A message with no text still shows when it carried files
        if !matches!(message.role.as_str(), "user" | "assistant" | "system") || (message.text.is_empty() && attachments.is_none()) {
            return None;
        }
        let date = chrono::DateTime::parse_from_rfc3339(&event.ts).map_or(0, |date| date.timestamp_millis());
        let mut value = json!({ "id": format!("engine-message:{position}"), "sender": message.role, "text": message.text, "date": date, "time": "" });
        if let Some(list) = attachments {
            value["attachments"] = list.iter().enumerate().map(|(index, file)| {
                let mut shown = json!({ "id": format!("att-{index}"), "name": file.get("name"), "type": file.get("type"), "size": file.get("size") });
                // A source the App can open itself is its preview; a kept data URL stays in the log
                // (shown without a query or fragment, which can hold a signed URL's token)
                if let Some(url) = file.get("url").and_then(Value::as_str).filter(|url| url.starts_with("http://") || url.starts_with("https://")) {
                    shown["previewUrl"] = json!(url.split(['?', '#']).next().unwrap_or(""));
                }
                shown
            }).collect();
        }
        if let Some(author) = event.data.get("author") {
            value["author"] = author.clone();
            if let Some(model) = author.get("model").and_then(Value::as_str).filter(|model| !model.is_empty()) {
                value["model"] = json!(model);
            }
        }
        Some(value)
    }).collect())
}

pub fn view(events: &[Event]) -> Vec<Value> {
    native_messages(events).unwrap_or_else(|| fold(events))
}

/// The App's messages as they stand now: each message's newest version, in the order the
/// messages first appeared (after their last deletion), deleted ones left out
pub fn fold(events: &[Event]) -> Vec<Value> {
    let mut order: Vec<String> = Vec::new();
    let mut latest: HashMap<String, (u64, Value)> = HashMap::new();
    for event in events {
        let Some(id) = event.str("msg_id") else { continue };
        match event.kind.as_str() {
            KIND => {
                let Some(message) = event.data.get("message") else { continue };
                if !latest.contains_key(id) {
                    order.push(id.to_string());
                }
                let first = latest.get(id).map_or(event.seq, |(first, _)| *first);
                latest.insert(id.to_string(), (first, message.clone()));
            }
            DELETED => {
                latest.remove(id);
                order.retain(|o| o != id);
            }
            _ => {}
        }
    }
    order.into_iter().filter_map(|id| latest.remove(&id).map(|(_, m)| m)).collect()
}

fn message_id(message: &Value) -> Option<&str> {
    message.get("id").and_then(Value::as_str).filter(|id| !id.is_empty())
}

/// Events that turn `current` into `wanted`: new and changed messages; with `replace`, also the
/// deletion of messages `wanted` no longer has. A message without an `id` is refused.
pub fn changes(current: &[Value], wanted: &[Value], replace: bool) -> Result<Vec<NewEvent>, String> {
    let now: HashMap<&str, &Value> = current.iter().filter_map(|m| message_id(m).map(|id| (id, m))).collect();
    let mut events = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, message) in wanted.iter().enumerate() {
        let id = message_id(message).ok_or_else(|| format!("messages[{i}] has no id"))?;
        if !seen.insert(id) {
            return Err(format!("messages[{i}]: the id '{id}' is sent twice"));
        }
        if now.get(id) != Some(&message) {
            events.push(NewEvent::new(KIND, json!({ "msg_id": id, "message": message })));
        }
    }
    if replace {
        for id in current.iter().filter_map(message_id) {
            if !seen.contains(id) {
                events.push(NewEvent::new(DELETED, json!({ "msg_id": id })));
            }
        }
    }
    Ok(events)
}

pub fn changes_for_log(log: &[Event], wanted: &[Value], replace: bool) -> Result<Vec<NewEvent>, String> {
    if let Some(native) = native_messages(log) {
        let mut events = changes(&[], &native, false)?;
        // Keep the App view after the first edit or deletion, including when
        // the edit removes the last native message.
        events.extend(changes(&native, wanted, replace)?);
        Ok(events)
    } else {
        changes(&fold(log), wanted, replace)
    }
}

/// Marks who wrote each change: a message from the user (`sender` or `role` "user") and a deletion are
/// the user's; any other message is the main agent's, with the message's own `model` when it has one
pub fn with_authors(events: Vec<NewEvent>, user: &str, model: &str) -> Vec<NewEvent> {
    events
        .into_iter()
        .map(|event| {
            let message = event.data.get("message");
            let who = message.and_then(|m| m.get("sender").or_else(|| m.get("role"))).and_then(Value::as_str);
            let author = if event.kind == DELETED || who == Some("user") {
                super::events::user_author(user)
            } else {
                let model = message.and_then(|m| m.get("model")).and_then(Value::as_str).unwrap_or(model);
                super::events::agent_author("main", model)
            };
            event.by(author)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::store::{EventStore, JsonlStore};

    #[test]
    fn native_transcript_opens_and_its_app_deletions_do_not_resurface() {
        let root = std::env::temp_dir().join(format!("cluaiz-native-msg-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        store.append("c", vec![
            NewEvent::new("message", json!({ "pos": 0, "role": "user", "text": "First draft" })),
            NewEvent::new("message.edited", json!({ "pos": 0, "role": "user", "text": "Edited question" })),
            NewEvent::new("message", json!({ "pos": 1, "role": "assistant", "text": "Saved reply" })),
            NewEvent::new("message", json!({ "pos": 2, "role": "user", "text": "Retracted question" })),
            NewEvent::new("message.retracted", json!({ "pos": 2 })),
        ]).unwrap();
        let log = store.read("c").unwrap().events;
        let native = view(&log);
        assert_eq!(native.len(), 2);
        assert_eq!(native[0]["text"], "Edited question");
        assert_eq!(native[1]["text"], "Saved reply");
        store.append("c", changes_for_log(&log, &[], true).unwrap()).unwrap();
        assert!(view(&store.read("c").unwrap().events).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_messages_show_their_attachments() {
        let root = std::env::temp_dir().join(format!("cluaiz-native-att-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        store.append("c", vec![
            NewEvent::new("message", json!({ "pos": 0, "role": "user", "text": "", "attachments": [
                { "name": "image-1.png", "type": "image/png", "size": 8, "part": "image_url", "blob": "sha256:00" },
                { "name": "report.pdf", "type": "", "size": 0, "part": "file_url", "url": "https://example.com/report.pdf?token=secret" }
            ] })),
            NewEvent::new("message", json!({ "pos": 1, "role": "assistant", "text": "" })),
        ]).unwrap();
        let native = view(&store.read("c").unwrap().events);
        assert_eq!(native.len(), 1, "an empty answer stays hidden; files with no text show");
        assert_eq!(native[0]["attachments"], json!([
            { "id": "att-0", "name": "image-1.png", "type": "image/png", "size": 8 },
            { "id": "att-1", "name": "report.pdf", "type": "", "size": 0, "previewUrl": "https://example.com/report.pdf" }
        ]));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_messages_fold_to_their_newest_version_in_first_order() {
        let root = std::env::temp_dir().join(format!("cluaiz-app-msg-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        let a = json!({ "id": "a", "text": "hi" });
        let b = json!({ "id": "b", "text": "hello" });
        store.append("c", changes(&[], &[a.clone(), b.clone()], false).unwrap()).unwrap();
        // A reaction on the first message: one new event, the order stays
        let starred = json!({ "id": "a", "text": "hi", "starred": true });
        let current = fold(&store.read("c").unwrap().events);
        let edits = changes(&current, &[starred.clone(), b.clone()], true).unwrap();
        assert_eq!(edits.len(), 1);
        store.append("c", edits).unwrap();
        assert_eq!(fold(&store.read("c").unwrap().events), vec![starred.clone(), b.clone()]);
        // Nothing changed: nothing written. A message removed: one deletion.
        assert!(changes(&fold(&store.read("c").unwrap().events), &[starred.clone(), b.clone()], true).unwrap().is_empty());
        store.append("c", changes(&fold(&store.read("c").unwrap().events), &[b.clone()], true).unwrap()).unwrap();
        assert_eq!(fold(&store.read("c").unwrap().events), vec![b.clone()]);
        assert!(changes(&[], &[json!({ "text": "no id" })], false).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
