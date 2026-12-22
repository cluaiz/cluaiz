//! A chat's event log, written from chat requests (architecture §11.1). The matching rules live
//! in `cluaiz_agents::memory::transcript`; this module feeds them the request and the turn.
//!
//! **Client mode** (default): the client sends the whole conversation; new, edited and
//! retracted messages are logged. **Engine mode** (`history: "engine"`): the client sends only
//! the new messages and the Engine puts the logged transcript in front of them. After each
//! answer the Engine logs its tool steps, tool loads and unloads, a compaction, and the answer.
//! Private chats (`temporary_chat`) log nothing.

use super::types::{ExternalMessage, MessageContent};
use cluaiz_agents::memory::transcript::{self, ClientMessage};
use cluaiz_agents::memory::{events, records, NewEvent};
use cluaiz_agents::RecordedStep;
use serde_json::{json, Value};

/// A new or edited message as it is logged, with the fields besides its text
fn client_message(message: &ExternalMessage, workspace: &str) -> ClientMessage {
    let mut extra = serde_json::Map::new();
    // OpenAI tool fields are logged as sent (rendering them comes later)
    if let Some(calls) = &message.tool_calls {
        extra.insert("tool_calls".into(), calls.clone());
    }
    if let Some(call_id) = &message.tool_call_id {
        extra.insert("tool_call_id".into(), json!(call_id));
    }
    extra.insert("workspace".into(), json!(workspace));
    ClientMessage { role: message.role.clone(), text: message.content.text_content(), id: message.id.clone(), extra }
}

/// The agent that answers in a session: its own name in an agent's session
/// (`<session>/agents/<name>`), else the main agent
fn agent_of(chat: &str) -> &str {
    match chat.rsplit_once("/agents/") {
        Some((_, name)) if !name.contains('/') => name,
        _ => "main",
    }
}

/// Message texts over the blob size are logged as blob references (`{"blob": "sha256:…"}`); the
/// transcript rules compare and render plain text, so those texts are read back first. A blob that
/// cannot be read leaves the reference, which reads as an empty text (as before).
pub(crate) fn with_blob_texts<'a>(store: &dyn cluaiz_agents::memory::EventStore, chat: &str, events: &'a [cluaiz_agents::memory::Event]) -> std::borrow::Cow<'a, [cluaiz_agents::memory::Event]> {
    // Chat messages (`message`, `message.edited`) and the App's own records (`app.message`)
    let is_blob_message = |e: &cluaiz_agents::memory::Event| e.data.get("text").and_then(|t| t.get("blob")).is_some();
    if !events.iter().any(is_blob_message) {
        return std::borrow::Cow::Borrowed(events);
    }
    let mut owned = events.to_vec();
    for event in owned.iter_mut().filter(|e| is_blob_message(e)) {
        let text = event.data.get("text").and_then(|t| t.get("blob")).and_then(Value::as_str).and_then(|reference| store.get_blob(chat, reference).ok());
        if let Some(bytes) = text {
            event.data.insert("text".into(), Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        }
    }
    std::borrow::Cow::Owned(owned)
}

/// Logs what a client request changed in the chat's transcript
pub fn ingest_request(chat: &str, messages: &[ExternalMessage], model: &str) -> Vec<cluaiz_agents::memory::Event> {
    let store = cluaiz_agents::memory::store_for(chat);
    // A person wrote the user messages: the session's owner; the rest was the main agent
    let owner = store.header(chat).ok().flatten().map(|h| cluaiz_agents::memory::directory::owner_of(&h).to_string()).unwrap_or_else(|| cluaiz_agents::memory::directory::LOCAL_USER.to_string());
    // The messages are compared borrowed; only new and edited ones are made into log entries
    let texts: Vec<std::borrow::Cow<str>> = messages.iter().map(|m| m.content.text_ref()).collect();
    let sent: Vec<transcript::SentRef> = messages.iter().zip(&texts).map(|(m, text)| (m.role.as_str(), text.as_ref(), m.id.as_deref())).collect();
    let workspace = super::recall::current_workspace();
    let result = store.read_shared(chat).and_then(|log| {
        let changes = transcript::changes(&with_blob_texts(store.as_ref(), chat, &log.events), &sent);
        // The shared log is let go before the append, which then extends it in place
        drop(log);
        let events = transcript::change_events(changes, |pos| client_message(&messages[pos], &workspace))
            .into_iter()
            .map(|event| {
                let author = match event.data.get("role").and_then(Value::as_str) {
                    Some("user") => events::user_author(&owner),
                    _ => events::agent_author(agent_of(chat), model),
                };
                event.by(author)
            })
            .collect();
        store.append(chat, events)
    });
    result.unwrap_or_else(|e| {
        tracing::warn!("⚠️ [Memory] Could not log the request of chat {}: {}", chat, e);
        Vec::new()
    })
}

/// The logged transcript as messages, for engine mode
pub fn history_messages(chat: &str) -> Vec<ExternalMessage> {
    let store = cluaiz_agents::memory::store_for(chat);
    match store.read_shared(chat) {
        Ok(log) => transcript::transcript(&with_blob_texts(store.as_ref(), chat, &log.events))
            .into_values()
            .map(|m| ExternalMessage { role: m.role, content: MessageContent::Text(m.text), ..Default::default() })
            .collect(),
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Could not read the transcript of chat {}: {}", chat, e);
            Vec::new()
        }
    }
}

/// Only a retry of the same question can inherit work from an interrupted attempt.
pub(super) fn interrupted_steps(chat: &str, ledger: &cluaiz_agents::ChatLedger, key: &str, count: usize) -> Vec<RecordedStep> {
    ledger.record(key).filter(|_| {
        let pos = count.saturating_sub(1) as u64;
        cluaiz_agents::memory::store_for(chat).read_shared(chat).is_ok_and(|log| {
            log.events.iter().rev().find(|e| match e.kind.as_str() {
                "turn.interrupted" => e.data.get("user_pos").and_then(Value::as_u64) == Some(pos),
                "message" | "message.edited" | "message.retracted" => true,
                _ => false,
            }).is_some_and(|e| e.kind == "turn.interrupted")
        })
    }).map(|record| record.steps.clone()).unwrap_or_default()
}

pub(super) fn combine_steps(mut previous: Vec<RecordedStep>, next: Vec<RecordedStep>) -> Vec<RecordedStep> {
    if previous.is_empty() {
        return next;
    }
    // The saved steps are redacted and re-serialised (`save_interruption`); the new ones are as the
    // model wrote them, so a repeated call is compared in the saved form
    let from = previous.len();
    for step in next {
        let call = records::redact_call(&step.call_xml);
        let repeated = previous[..from].iter().any(|saved| saved.name == step.name && saved.result == step.result && records::redact_call(&saved.call_xml) == call);
        if !repeated {
            previous.push(step);
        }
    }
    previous
}

/// A failed generation has no answer. Log the completed work for recall and
/// keep the same steps for rendering the next request, without a success card.
pub(super) fn save_interruption(chat: &str, mut record: cluaiz_agents::TurnRecord, tool_events: &[Value], compaction: Option<&Value>, count: usize, model: &str) {
    let mut ledger = cluaiz_agents::ChatLedger::get(chat);
    let previous = interrupted_steps(chat, &ledger, &record.key, count);
    ingest_turn(chat, &record.steps, tool_events, compaction, None, count, model);
    for step in &mut record.steps {
        step.call_xml = records::redact_call(&step.call_xml);
    }
    record.steps = combine_steps(previous, record.steps);
    ledger.set_turn(record);
    ledger.bindings = cluaiz_agents::SessionToolManager::get_session_tools(chat);
    cluaiz_agents::ChatLedger::put(chat, ledger);
}

/// Logs what the Engine did in a turn (a compaction, tool loads and unloads, tool steps) and its
/// answer at position `answer_pos`, then makes the log durable
pub fn ingest_turn(chat: &str, steps: &[RecordedStep], tool_events: &[Value], compaction: Option<&Value>, answer: Option<&str>, answer_pos: usize, model: &str) -> Vec<cluaiz_agents::memory::Event> {
    let mut events = Vec::new();
    if let Some(compaction) = compaction.filter(|c| !c.is_null()) {
        events.push(NewEvent::new("context_edit", json!({ "op": "compaction", "detail": compaction })));
    }
    for event in tool_events {
        if event.get("op").and_then(Value::as_str) == Some("approval") {
            events.push(NewEvent::new("approval", event.clone()));
        } else {
            events.push(NewEvent::new("context_edit", json!({ "op": event.get("op"), "target": event.get("target"), "ok": event.get("ok") })));
        }
    }
    for (index, step) in steps.iter().enumerate() {
        // Secrets in the arguments are taken out before the call is logged
        let call = records::redact_call(&step.call_xml);
        let files = records::call_json(&step.call_xml)
            .and_then(|c| c.get("arguments").cloned())
            .map(|args| records::files_touched(&args))
            .unwrap_or_default();
        events.push(NewEvent::new("tool_call", json!({ "step": index, "tool": step.name, "call": call, "files": files })));
        events.push(NewEvent::new("tool_result", json!({ "step": index, "tool": step.name, "result": step.result })));
    }
    // An interrupted turn has no assistant slot. Bind its work to the question instead.
    events.push(match answer {
        Some(text) => transcript::answer_event(text, answer_pos),
        None => NewEvent::new("turn.interrupted", json!({ "user_pos": answer_pos.saturating_sub(1) })),
    });
    // Everything of the turn was done by the main agent with this model
    let author = events::agent_author(agent_of(chat), model);
    let events: Vec<NewEvent> = events.into_iter().map(|e| e.by(author.clone())).collect();
    let store = cluaiz_agents::memory::store_for(chat);
    match store.append(chat, events) {
        Ok(written) => {
            if let Err(e) = store.sync(chat) {
                tracing::warn!("⚠️ [Memory] Could not sync the log of chat {}: {}", chat, e);
            }
            written
        }
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Could not log the turn of chat {}: {}", chat, e);
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_agents::memory::{EventStore, JsonlStore};

    /// A user message over the blob size (8 KB) is logged as a blob reference. Engine-mode history
    /// and the client-mode compare must read its text back: before, it rendered as an empty message
    /// and the model never saw it on the next turn.
    #[test]
    fn a_message_kept_as_a_blob_comes_back_in_the_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonlStore::new(dir.path().to_path_buf());
        let big = format!("The secret number is 4817. {}", "padding ".repeat(2_000));
        store
            .append("s1", vec![
                NewEvent::new("message", json!({ "role": "user", "text": big, "pos": 0 })),
                NewEvent::new("message", json!({ "role": "assistant", "text": "OK.", "pos": 1 })),
            ])
            .unwrap();
        let log = store.read("s1").unwrap();
        assert!(log.events[0].data["text"].is_object(), "the long text is logged as a blob");
        assert_eq!(transcript::transcript(&log.events)[&0].text, "", "the bare rules cannot read a blob");

        let resolved = with_blob_texts(&store, "s1", &log.events);
        let messages = transcript::transcript(&resolved);
        assert_eq!(messages[&0].text, big);
        assert_eq!(messages[&1].text, "OK.");
        // The same conversation sent again by a client is no change
        let sent: Vec<transcript::SentRef> = vec![("user", big.as_str(), None), ("assistant", "OK.", None)];
        assert!(transcript::change_events(transcript::changes(&resolved, &sent), |_| unreachable!()).is_empty());
        // A log without blobs is used as it is
        assert!(matches!(with_blob_texts(&store, "s1", &log.events[1..]), std::borrow::Cow::Borrowed(_)));
    }
}
