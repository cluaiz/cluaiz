//! A chat's event log, written from chat requests (architecture §11.1). The matching rules live
//! in `cluaiz_agents::memory::transcript`; this module feeds them the request and the turn.
//!
//! **Client mode** (default): the client sends the whole conversation; new, edited and
//! retracted messages are logged. **Engine mode** (`history: "engine"`): the client sends only
//! the new messages and the Engine puts the logged transcript in front of them. After each
//! answer the Engine logs its tool steps, tool loads and unloads, a compaction, and the answer.
//! Private chats (`temporary_chat`) log nothing.

use super::types::{ContentPart, ExternalMessage, MessageContent};
use cluaiz_agents::memory::transcript::{self, ClientMessage};
use cluaiz_agents::memory::{events, records, NewEvent};
use cluaiz_agents::RecordedStep;
use serde_json::{json, Value};

/// A media part's kind (its OpenAI part type) and its source as sent
fn media_of(part: &ContentPart) -> Option<(&'static str, String)> {
    Some(match part {
        ContentPart::Text { .. } => return None,
        ContentPart::ImageUrl { image_url } => ("image_url", image_url.url.clone()),
        ContentPart::AudioUrl { audio_url } => ("audio_url", audio_url.url.clone()),
        ContentPart::FileUrl { file_url } => ("file_url", file_url.url.clone()),
        ContentPart::VideoUrl { video_url } => ("video_url", video_url.url.clone()),
        ContentPart::InputAudio { input_audio } => ("input_audio", format!("data:audio/{};base64,{}", input_audio.format, input_audio.data)),
    })
}

/// The media of a message as logged attachments, `{name, type, size, part}` with the media
/// itself: a data URL as a blob of the session (`blob`), any other source as it was sent (`url`).
/// A data URL over the attachment limit (`media.limits`) is listed without its bytes.
fn attachments(store: &dyn cluaiz_agents::memory::EventStore, chat: &str, content: &MessageContent) -> Vec<Value> {
    let MessageContent::Array(parts) = content else { return Vec::new() };
    let limit = cluaiz_core::Settings::current().media.limits.max_input_bytes();
    parts.iter().filter_map(media_of).enumerate().map(|(index, (part, url))| {
        let stem = if part == "input_audio" { "audio" } else { part.trim_end_matches("_url") };
        let Some((head, data)) = url.strip_prefix("data:").and_then(|rest| rest.split_once(',')) else {
            // A signed URL carries its token in the query: only the address is kept
            let address = url.split(['?', '#']).next().unwrap_or("");
            let file = address.rsplit(['/', '\\']).next().unwrap_or("").to_string();
            let name = if file.is_empty() { format!("{stem}-{}", index + 1) } else { file };
            return json!({ "name": name, "type": "", "size": 0, "part": part, "url": address });
        };
        let kind = head.split(';').next().unwrap_or("").to_string();
        let padding = data.bytes().rev().take_while(|b| *b == b'=').count() as u64;
        let size = (data.len() as u64 * 3 / 4).saturating_sub(padding);
        let extension = kind.rsplit('/').next().filter(|sub| !sub.is_empty() && sub.chars().all(char::is_alphanumeric) && kind.contains('/'));
        let name = match extension {
            Some(extension) => format!("{stem}-{}.{extension}", index + 1),
            None => format!("{stem}-{}", index + 1),
        };
        let mut entry = json!({ "name": name, "type": kind, "size": size, "part": part });
        if size <= limit {
            match store.put_blob(chat, url.as_bytes()) {
                Ok(reference) => entry["blob"] = json!(reference),
                Err(e) => tracing::warn!("⚠️ [Memory] Could not keep an attachment of chat {}: {}", chat, e),
            }
        }
        entry
    }).collect()
}

/// A new or edited message as it is logged, with the fields besides its text
fn client_message(store: &dyn cluaiz_agents::memory::EventStore, chat: &str, message: &ExternalMessage, workspace: &str) -> ClientMessage {
    let mut extra = serde_json::Map::new();
    let media = attachments(store, chat, &message.content);
    if !media.is_empty() {
        extra.insert("attachments".into(), Value::Array(media));
    }
    // OpenAI tool fields are logged as sent (rendering them comes later)
    if let Some(calls) = &message.tool_calls {
        extra.insert("tool_calls".into(), calls.clone());
    }
    if let Some(call_id) = &message.tool_call_id {
        extra.insert("tool_call_id".into(), json!(call_id));
    }
    if let Some(job) = &message.job {
        extra.insert("job".into(), job.about.clone());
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

/// Logs what a client request changed in the chat's transcript. `asked_by` wrote its user messages, also
/// in a chat of somebody else that is shared with them; a message of somebody unknown names no author
pub fn ingest_request(chat: &str, messages: &[ExternalMessage], model: &str, asked_by: Option<&str>) -> Vec<cluaiz_agents::memory::Event> {
    let store = cluaiz_agents::memory::store_for(chat);
    // The messages are compared borrowed; only new and edited ones are made into log entries
    let texts: Vec<std::borrow::Cow<str>> = messages.iter().map(|m| m.content.text_ref()).collect();
    let sent: Vec<transcript::SentRef> = messages.iter().zip(&texts).map(|(m, text)| (m.role.as_str(), text.as_ref(), m.id.as_deref())).collect();
    let workspace = super::recall::current_workspace();
    let result = store.read_shared(chat).and_then(|log| {
        let changes = transcript::changes(&with_blob_texts(store.as_ref(), chat, &log.events), &sent);
        // The shared log is let go before the append, which then extends it in place
        drop(log);
        let events = transcript::change_events(changes, |pos| client_message(store.as_ref(), chat, &messages[pos], &workspace))
            .into_iter()
            .map(|event| {
                let at = event.data.get("pos").and_then(Value::as_u64).and_then(|pos| messages.get(pos as usize));
                let author = match event.data.get("role").and_then(Value::as_str) {
                    // The result of a job stands where a question stands, but nobody asked it
                    Some("user") if at.is_some_and(|m| m.job.is_some()) => events::agent_author(at.and_then(|m| m.job.as_ref()).map_or("main", |j| &j.agent), ""),
                    Some("user") => match asked_by {
                        Some(user) => events::user_author(user),
                        None => return event,
                    },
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
        Ok(log) => {
            let jobs: std::collections::HashMap<&str, super::types::JobResult> = log.events.iter().filter_map(|e| {
                let agent = e.data.get("author").and_then(|a| a["agent"].as_str()).unwrap_or("main");
                Some((e.id.as_str(), super::types::JobResult { agent: agent.into(), about: e.data.get("job")?.clone() }))
            }).collect();
            transcript::transcript(&with_blob_texts(store.as_ref(), chat, &log.events))
                .into_values()
                .map(|m| ExternalMessage { job: jobs.get(m.event_id.as_str()).cloned(), role: m.role, content: MessageContent::Text(m.text), ..Default::default() })
                .collect()
        }
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Could not read the transcript of chat {}: {}", chat, e);
            Vec::new()
        }
    }
}

/// The last message of the chat still waits for its answer: another turn is at work on it
pub(crate) fn unanswered(chat: &str) -> bool {
    history_messages(chat).last().is_some_and(|m| m.role == "user")
}

/// Writes a message of the assistant that answers nothing: what a call said by itself (`kind`). Not when it
/// stands there already, because the client sent it with a typed question
pub(crate) fn log_unasked(chat: &str, kind: &str, text: &str, model: &str) {
    let messages = history_messages(chat);
    if messages.iter().rev().take(6).any(|m| m.role == "assistant" && m.content.text_ref() == text) {
        return;
    }
    let mut event = transcript::answer_event(text, messages.len());
    event.data.insert("said".into(), json!(kind));
    let store = cluaiz_agents::memory::store_for(chat);
    if let Err(e) = store.append(chat, vec![event.by(events::agent_author(agent_of(chat), model))]) {
        tracing::warn!("⚠️ [Memory] Could not log what the call said in chat {}: {}", chat, e);
    }
}

/// A function that was called for the last question after its answer was written. The next request renders it
/// with that question, as a call of the model; the log and the App do not have it. Not when the chat went on
pub(crate) fn add_late_step(chat: &str, question: &str, name: &str, arguments: &Value, result: &str) {
    let messages = history_messages(chat);
    let asked: Vec<_> = messages.iter().filter(|m| m.role == "user").map(|m| m.content.text_content()).collect();
    if asked.last().is_none_or(|last| last.trim() != question.trim()) {
        return;
    }
    let seen = asked[..asked.len() - 1].iter().filter(|text| text.trim() == question.trim()).count();
    let key = cluaiz_agents::turn_key(question, seen);
    let mut ledger = cluaiz_agents::ChatLedger::get(chat);
    let mut record = ledger.record(&key).cloned().unwrap_or_else(|| cluaiz_agents::TurnRecord { key, block: String::new(), steps: Vec::new() });
    let call = json!({ "name": name, "arguments": arguments });
    let call_xml = format!("{}\n{call}\n{}", cluaiz_core::tool_calls::OPEN, cluaiz_core::tool_calls::CLOSE);
    record.steps.push(RecordedStep { call_xml, name: name.to_owned(), result: result.to_owned() });
    ledger.set_turn(record);
    cluaiz_agents::ChatLedger::put(chat, ledger);
}

/// Writes the result of a job into the chat without asking a model. The empty answer keeps questions and
/// answers in turn, as for a stopped turn. Call it only while no turn is at work (`unanswered`)
pub(crate) fn log_job(chat: &str, result: ExternalMessage, model: &str) {
    let mut messages = history_messages(chat);
    messages.push(result);
    let answer_pos = messages.len();
    ingest_request(chat, &messages, model, None);
    ingest(chat, &[], &[], None, Some(""), answer_pos, model, "not_told");
}

/// Gives a question whose turn was dropped its answer, the text until then: the next question of the chat
/// follows an answer
pub(crate) fn close_question(chat: &str, text: &str, model: &str) {
    let messages = history_messages(chat);
    if messages.last().is_some_and(|m| m.role == "user") {
        ingest(chat, &[], &[], None, Some(text), messages.len(), model, "stopped");
    }
}

/// Takes the result of a job, and what was said about it, out of the transcript: nothing of it was heard,
/// and it is told again later. `about` are fields of its `job`. Not when the chat went on after it.
pub(crate) fn retract_job(chat: &str, about: &Value) -> bool {
    let store = cluaiz_agents::memory::store_for(chat);
    let retracted = store.read_shared(chat).and_then(|log| {
        let is_it = |id: &str| {
            log.events.iter().rev().find(|e| e.id == id).and_then(|e| e.data.get("job")).is_some_and(|job| {
                about.as_object().is_some_and(|fields| fields.iter().all(|(name, value)| job.get(name) == Some(value)))
            })
        };
        let messages = transcript::transcript(&log.events);
        let last: Vec<_> = messages.iter().rev().take(2).collect();
        let Some(at) = last.iter().position(|(_, m)| is_it(&m.event_id)).filter(|&at| at == 0 || last[0].1.role == "assistant") else {
            return Ok(false);
        };
        let events = last[..=at].iter().map(|(pos, m)| NewEvent::new("message.retracted", json!({ "pos": pos, "retracts": m.event_id }))).collect();
        drop(log);
        store.append(chat, events).map(|_| true)
    });
    retracted.unwrap_or_else(|e| {
        tracing::warn!("⚠️ [Memory] Could not take a job's result out of chat {}: {}", chat, e);
        false
    })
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
    ingest(chat, steps, tool_events, compaction, answer, answer_pos, model, "")
}

/// The same. `no_answer` says why an answer without text is one: `stopped`, `empty`, `only_thought` or
/// `not_told`. It keeps the place, because questions and answers take turns, but it is no message
#[allow(clippy::too_many_arguments)]
pub(crate) fn ingest(chat: &str, steps: &[RecordedStep], tool_events: &[Value], compaction: Option<&Value>, answer: Option<&str>, answer_pos: usize, model: &str, no_answer: &str) -> Vec<cluaiz_agents::memory::Event> {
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
        Some(text) => {
            let mut event = transcript::answer_event(text, answer_pos);
            if text.trim().is_empty() && !no_answer.is_empty() {
                event.data.insert("no_answer".into(), json!(no_answer));
            }
            event
        }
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

    /// A turn stopped before its first word still has a reply in the log, so the next question does not
    /// follow another one: strict chat templates refuse two user messages in a row
    #[test]
    fn a_stopped_turn_leaves_question_and_reply_in_turn() {
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        ingest_request(chat, &[user("One?")], "model", Some("u_owner"));
        ingest_turn(chat, &[], &[], None, Some(""), 1, "model");
        let mut next = history_messages(chat);
        next.push(user("Two?"));
        ingest_request(chat, &next, "model", Some("u_owner"));
        let roles: Vec<String> = history_messages(chat).into_iter().map(|m| m.role).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
    }

    /// A job's result is written by its agent, never as words of the user, and one that nobody heard can
    /// be taken back
    #[test]
    fn a_job_result_is_not_a_question_of_the_user() {
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        let result = |task: &str| ExternalMessage {
            job: Some(super::super::types::JobResult { agent: "job-1".into(), about: json!({ "task_id": task, "title": "Prices", "status": "completed" }) }),
            ..user("The job has finished.\n\nRice is cheaper.")
        };
        ingest_request(chat, &[user("Compare the prices")], "model", Some("u_owner"));
        assert!(unanswered(chat));
        ingest_turn(chat, &[], &[], None, Some("I start it."), 1, "model");
        assert!(!unanswered(chat));
        log_job(chat, result("t_1"), "model");
        let events = cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events;
        let logged = events.iter().find(|e| e.data.get("job").is_some()).unwrap();
        assert_eq!((&logged.data["author"], &logged.data["pos"]), (&json!({ "agent": "job-1" }), &json!(2)));
        assert_eq!(logged.data["job"]["task_id"], "t_1");
        // Another job, or a chat that went on: nothing is taken back
        assert!(!retract_job(chat, &json!({ "task_id": "t_2" })));
        assert!(retract_job(chat, &json!({ "task_id": "t_1", "status": "completed" })));
        let texts: Vec<String> = history_messages(chat).into_iter().map(|m| m.content.text_content()).collect();
        assert_eq!(texts, ["Compare the prices", "I start it."]);
        log_job(chat, result("t_1"), "model");
        let mut next = history_messages(chat);
        next.push(user("Thanks"));
        ingest_request(chat, &next, "model", Some("u_owner"));
        assert!(!retract_job(chat, &json!({ "task_id": "t_1" })));
        assert_eq!(history_messages(chat).len(), 5);
    }

    /// The log and the App keep a whole result; every prompt has only its beginning, marked as a job's, and
    /// the rows of a start never reach a prompt
    #[test]
    fn a_long_job_result_does_not_fill_the_prompt() {
        use crate::handlers::chat::context_plan::{render_history, HistoryMode};
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        ingest_request(chat, &[user("Compare the prices")], "model", Some("u_owner"));
        let started = NewEvent::new("job.started", json!({ "task_id": "t_1", "title": "Prices", "agent": "job-1", "text": "Compare" }));
        cluaiz_agents::memory::store_for(chat).append(chat, vec![started]).unwrap();
        ingest_turn(chat, &[], &[], None, Some("I start it."), 1, "model");
        let whole = format!("[Background job] It has finished.\n\n{}", "क".repeat(50_000));
        let about = json!({ "task_id": "t_1", "status": "completed" });
        log_job(chat, ExternalMessage { job: Some(super::super::types::JobResult { agent: "job-1".into(), about }), ..user(&whole) }, "model");
        let mut messages = history_messages(chat);
        assert_eq!(messages[2].content.text_content(), whole);
        messages.push(user("Thanks"));
        let prompt = render_history(&messages, None, true, HistoryMode::Recent, 4, None).messages;
        assert_eq!(prompt.len(), 5, "question, answer, result, its empty answer, question");
        let shown = prompt[2].content.text_content();
        assert!(shown.starts_with("[Background job] It has finished.\n\nक") && shown.contains("क (…)\n\n"));
        assert!(shown.ends_with("[Only the first 2400 of 50000 characters of this report are here. task_id: t_1]"), "{shown}");
        assert_eq!(shown.chars().filter(|c| *c == 'क').count(), 2400);
        // The next request finds the log as it was: nothing counts as edited
        ingest_request(chat, &messages, "model", Some("u_owner"));
        let events = cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events;
        assert!(events.iter().all(|e| e.kind != "message.edited"));
    }

    /// A call greets before the first question: the log has an answer without a question, and it is not
    /// written again when an app sends the whole chat with a typed question
    #[test]
    fn what_a_call_said_by_itself_is_a_message_of_the_assistant() {
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        log_unasked(chat, "greeting", "Hello, what can I do for you?", "model");
        let mut messages = history_messages(chat);
        messages.push(user("Find a train"));
        ingest_request(chat, &messages, "model", Some("u_owner"));
        ingest_turn(chat, &[], &[], None, Some("I look."), 2, "model");
        log_unasked(chat, "update", "They read the timetable.", "model");
        log_unasked(chat, "update", "They read the timetable.", "model");
        let rows: Vec<_> = history_messages(chat).into_iter().map(|m| (m.role, m.content.text_content())).collect();
        assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["assistant", "user", "assistant", "assistant"]);
        assert!(!unanswered(chat));
        let events = cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events;
        assert!(events.iter().all(|e| e.kind == "message"));
        let view = cluaiz_agents::memory::app_messages::view(&events);
        assert_eq!((&view[0]["sender"], &view[0]["said"], &view[3]["said"]), (&json!("assistant"), &json!("greeting"), &json!("update")));
        assert!(view[2].get("said").is_none());
    }

    /// The job was started after the answer: the next request shows its call, so it is not started twice
    #[test]
    fn a_job_started_after_the_answer_is_seen_by_the_next_question() {
        use crate::handlers::chat::context_plan::{render_history, HistoryMode};
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        for at in 0..2 {
            let mut messages = history_messages(chat);
            messages.push(user("Find a train"));
            ingest_request(chat, &messages, "model", Some("u_owner"));
            ingest_turn(chat, &[], &[], None, Some("Someone is on it."), at * 2 + 1, "model");
        }
        let count = cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events.len();
        add_late_step(chat, "Find a train", "start_job", &json!({ "task": "Find a train" }), r#"{"started":true}"#);
        add_late_step(chat, "Another question", "start_job", &json!({ "task": "x" }), "{}");
        assert_eq!(cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events.len(), count, "the log is as it was");
        let mut messages = history_messages(chat);
        messages.push(user("And how far is it?"));
        let ledger = cluaiz_agents::ChatLedger::get(chat);
        let prompt = render_history(&messages, Some(&ledger), true, HistoryMode::Recent, 4, None).messages;
        let roles: Vec<_> = prompt.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "user", "assistant", "tool", "assistant", "user"]);
        assert!(prompt[3].content.text_content().contains("start_job") && prompt[4].content.text_content().contains("started"));
        cluaiz_agents::ChatLedger::delete(chat);
    }

    #[test]
    fn an_answer_without_text_says_why_and_is_not_shown() {
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let user = |text: &str| ExternalMessage { role: "user".into(), content: MessageContent::Text(text.into()), ..Default::default() };
        for (at, why) in ["only_thought", "empty", ""].into_iter().enumerate() {
            let mut messages = history_messages(chat);
            messages.push(user("Hi"));
            ingest_request(chat, &messages, "model", Some("u_owner"));
            ingest(chat, &[], &[], None, Some(if why.is_empty() { "Hello" } else { " " }), at * 2 + 1, "model", why);
        }
        let mut messages = history_messages(chat);
        messages.push(user("Hi"));
        ingest_request(chat, &messages, "model", Some("u_owner"));
        close_question(chat, "", "model");
        let events = cluaiz_agents::memory::store_for(chat).read(chat).unwrap().events;
        let why: Vec<_> = events.iter().filter(|e| e.data["role"] == "assistant").map(|e| e.data.get("no_answer").cloned()).collect();
        assert_eq!(why, [Some(json!("only_thought")), Some(json!("empty")), None, Some(json!("stopped"))]);
        assert_eq!(history_messages(chat).len(), 8, "questions and answers take turns");
    }

    /// An automation step sends a file with its question: the model saw it, so the log keeps it
    #[test]
    fn a_message_with_media_logs_its_attachments() {
        let chat = &cluaiz_agents::memory::new_session_id();
        cluaiz_agents::memory::external::register_external(chat);
        let content: MessageContent = serde_json::from_value(json!([
            { "type": "text", "text": "What is in it?" },
            { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0KGgo=" } },
            { "type": "file_url", "file_url": { "url": "https://example.com/files/report.pdf?X-Amz-Signature=abc123#page=2" } },
            { "type": "input_audio", "input_audio": { "data": "UklGRg==", "format": "wav" } }
        ])).unwrap();
        let only_media: MessageContent = serde_json::from_value(json!([
            { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,/9j/4AAQ" } }
        ])).unwrap();
        let user = |content| ExternalMessage { role: "user".into(), content, ..Default::default() };
        ingest_request(chat, &[user(content), user(only_media)], "model", Some("u_owner"));
        let store = cluaiz_agents::memory::store_for(chat);
        let events = store.read(chat).unwrap().events;
        assert_eq!(events[0].data["text"], "What is in it?");
        let logged = events[0].data["attachments"].as_array().unwrap();
        assert_eq!(logged.len(), 3);
        assert_eq!(logged[0]["name"], "image-1.png");
        assert_eq!(logged[0]["type"], "image/png");
        assert_eq!(logged[0]["size"], 8);
        let blob = store.get_blob(chat, logged[0]["blob"].as_str().unwrap()).unwrap();
        assert_eq!(blob, b"data:image/png;base64,iVBORw0KGgo=");
        assert_eq!(logged[1]["name"], "report.pdf");
        assert_eq!(logged[1]["url"], "https://example.com/files/report.pdf", "no signature or fragment is kept");
        assert_eq!(logged[2]["name"], "audio-3.wav");
        assert_eq!(logged[2]["part"], "input_audio");
        // A message with media and no text is logged too
        assert_eq!(events[1].data["text"], "");
        assert_eq!(events[1].data["attachments"][0]["name"], "image-1.jpeg");
        // The App's view shows them
        let view = cluaiz_agents::memory::app_messages::view(&events);
        assert_eq!(view.len(), 2);
        assert_eq!(view[0]["attachments"][1]["name"], "report.pdf");
        assert_eq!(view[1]["text"], "");
        assert_eq!(view[1]["attachments"][0]["type"], "image/jpeg");
    }
}
