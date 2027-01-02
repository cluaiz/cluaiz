//! The chat a model step names in `session` (docs/automation/steps/ask.md): the same sessions
//! the App's chat uses, under `<CLUAIZ_HOME>/memory/sessions/<id>/`.
//!
//! - A chat that exists and the run's user may write to is used as it is: its header (project,
//!   title, the App's fields) is never changed.
//! - Any other text is a name for a chat of this automation. The first run makes the chat with an
//!   id from the Engine (`s_<date>_<time>_<4 random>`, as `sessions.create` makes one; a client
//!   never makes a session id) and keeps `name -> id` in the automation's `state/chats.json`; later
//!   runs continue that chat. The new chat is linked to the automation: kind `chat`, `parent` the
//!   automation's session, its project when the automation belongs to one, and
//!   `app: { source: "automation", automation }`.
//!
//! The run acts for the owner of its automation's session (the user who made it).
//!
//! Only a plain chat (kind `chat`) of the automation's own project (or the user's personal chats
//! for a personal automation, or a project in `permissions.projects`) may be named: never a run,
//! an agent's session or another project's chat (`permissions::chat_allowed`).
//!
//! One exchange per step: the step's first request goes through the chat, which logs the step's
//! message and the answer. The requests after it (tool rounds, schema retries) are sent without
//! the chat; when there were any, [`end`] logs the final answer with the chat's own `ingest_turn`,
//! each call and result as a tool step, at the first answer's place. When the step failed with no
//! answer in the chat, it takes back the step's message and the empty first answer. The chat keeps
//! only messages a provider accepts when a later run sends them again: no empty answer, and no two
//! user messages in a row (strict chat templates refuse both).

use cluaiz_agents::memory::{self, directory, store_for, HeaderChange, SessionHeader};
use cluaiz_automation::host::{ChatEnd, ChatSession, RunInfo};
use cluaiz_automation::{permissions, AutomationError, Kind};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// One run at a time makes a chat for a name, so two runs at once do not make two
static MAKING: Mutex<()> = Mutex::new(());

fn unavailable(error: impl std::fmt::Display) -> AutomationError {
    AutomationError::new(Kind::Unavailable, format!("the chat store could not be used: {error}"))
}

/// The automation's session, as `runs.rs` names it
fn automation_session(run: &RunInfo) -> String {
    crate::runs::automation_session(run.project_id.as_deref().unwrap_or(&run.project), &run.automation)
}

/// The user a run acts for: who saved its automation, else the owner of its project
pub(crate) fn run_user(run: &RunInfo) -> String {
    run.user.clone().unwrap_or_else(|| crate::runs::project_owner(run.project_id.as_deref().unwrap_or(&run.project)))
}

/// `state/chats.json` of the automation: the chats it made, by name
fn names_file(run: &RunInfo) -> PathBuf {
    cluaiz_core::EnvironmentManager::current().session_dir(&automation_session(run)).join("state").join("chats.json")
}

/// The chats this automation made; no file yet is none. A file that cannot be read or parsed is
/// an error, never an empty list, so a run does not make a second chat for a name
fn read_names(run: &RunInfo) -> Result<Map<String, Value>, AutomationError> {
    let file = names_file(run);
    match std::fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| unavailable(format!("{} is not valid: {error}", file.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(unavailable(format!("{}: {error}", file.display()))),
    }
}

/// Writes the name list whole or not at all: a temporary file next to it, then a rename
fn write_names(run: &RunInfo, names: Map<String, Value>) -> Result<(), AutomationError> {
    let file = names_file(run);
    let folder = file.parent().ok_or_else(|| unavailable("no state folder"))?;
    std::fs::create_dir_all(folder).map_err(unavailable)?;
    let temp = folder.join(format!("chats.json.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&temp, serde_json::to_vec_pretty(&Value::Object(names)).map_err(unavailable)?).map_err(unavailable)?;
    std::fs::rename(&temp, &file).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        unavailable(error)
    })
}

/// A chat's messages so far, as the chat pipeline reads them for `history: "engine"`
fn history(id: &str) -> Vec<Value> {
    cluaiz_api::handlers::chat::ingest_events::history_messages(id).into_iter().map(|m| json!({ "role": m.role, "content": m.content.text_content() })).collect()
}

/// A chat that exists, when the user may write to it and the automation may use it (a plain
/// chat of its own project, `permissions::chat_allowed`); `Ok(None)` when there is no such chat
fn existing(run: &RunInfo, project: Option<&str>, id: &str, user: &str) -> Result<Option<ChatSession>, AutomationError> {
    let store = store_for(id);
    let (kind, chat_project) = match store.header(id).map_err(unavailable)? {
        Some(header) if !directory::may_open(&header, user) => return Err(AutomationError::new(Kind::NotFound, format!("there is no chat `{id}` this automation may use"))),
        Some(header) if !directory::may_write(&header, user) => return Err(AutomationError::new(Kind::Permission, format!("the chat `{id}` is read-only for the automation's user"))),
        Some(header) => (header.kind, header.project_id),
        // A log written before headers existed is still a chat, as the chat pipeline reads it
        None if store.last_seq(id).map_err(unavailable)? > 0 => (None, None),
        None => return Ok(None),
    };
    permissions::chat_allowed(&run.permissions, project, id, kind.as_deref(), chat_project.as_deref()).map_err(|why| AutomationError::new(Kind::Permission, why))?;
    Ok(Some(ChatSession { id: id.to_string(), history: history(id), new: false }))
}

/// The automation's project, when it is a registered one; `None`: the user's personal chats
fn own_project(run: &RunInfo) -> Result<Option<String>, AutomationError> {
    match run.project_id.as_deref() {
        Some(id) => Ok(cluaiz_agents::workspace::projects::Projects::shared().get(id).map_err(unavailable)?.map(|_| id.to_string())),
        None => Ok(None),
    }
}

/// The chat for `name`: an existing chat with that id, the chat this automation made for that
/// name, or a new one
pub(crate) fn open(run: &RunInfo, name: &str) -> Result<ChatSession, AutomationError> {
    let user = run_user(run);
    let _ = directory::ensure_user(&user);
    let project = own_project(run)?;
    if let Some(chat) = existing(run, project.as_deref(), name, &user)? {
        return Ok(chat);
    }
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    let mut names = read_names(run)?;
    if let Some(id) = names.get(name).and_then(Value::as_str) {
        if let Some(chat) = existing(run, project.as_deref(), id, &user)? {
            return Ok(chat);
        }
    }
    let parent_id = automation_session(run);
    let parent: Option<SessionHeader> = store_for(&parent_id).header(&parent_id).map_err(unavailable)?;
    let org = match &parent {
        Some(parent) => directory::org_of(parent),
        None => cluaiz_agents::workspace::org_for_new(&user, project.as_deref()).map_err(unavailable)?,
    };
    let share = directory::org(&org).map_err(unavailable)?.and_then(|o| o.settings.default_share);
    // A project's automation makes a project chat; any other is the user's own
    let id = memory::new_session_id_in(memory::MadeIn { org: Some(&org), project: project.is_some(), ..Default::default() });
    if let Some(project) = &project {
        memory::backends::config::set_route(&id, Some(project)).map_err(unavailable)?;
    }
    let change = HeaderChange {
        title: Some(Some(name.to_string())),
        project_id: Some(project),
        app: Some(Some(json!({ "source": "automation", "automation": run.automation }))),
        owner: Some(Some(user)),
        org_id: Some(Some(org)),
        share: Some(share),
        kind: Some(Some("chat".into())),
        parent: Some(Some(parent_id)),
        ..Default::default()
    };
    store_for(&id).set_header(&id, change).map_err(unavailable)?;
    names.insert(name.to_string(), Value::String(id.clone()));
    write_names(run, names)?;
    Ok(ChatSession { id, history: Vec::new(), new: true })
}

/// The tool rounds of a step (each assistant message's calls and the `tool` messages that answer
/// them), as the chat records tool steps
pub(crate) fn tool_steps(rounds: &[Value]) -> Vec<cluaiz_agents::RecordedStep> {
    let result_of = |id: &str| rounds.iter().find(|m| m["role"] == "tool" && m["tool_call_id"] == id).map(|m| cluaiz_automation::refs::to_text(&m["content"])).unwrap_or_default();
    rounds
        .iter()
        .flat_map(|m| m["tool_calls"].as_array().cloned().unwrap_or_default())
        .map(|call| {
            let name = call["function"]["name"].as_str().unwrap_or_default().to_string();
            let arguments = call["function"]["arguments"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).unwrap_or_else(|| call["function"]["arguments"].clone());
            cluaiz_agents::RecordedStep {
                call_xml: format!("<tool_call>\n{}\n</tool_call>", json!({ "name": name, "arguments": arguments })),
                result: result_of(call["id"].as_str().unwrap_or_default()),
                name,
            }
        })
        .collect()
}

/// How a step that asked more than once ended in its chat (`StepHost::end_chat`). The chat logged
/// the step's message and its first answer; with a final answer, its tool steps and that answer
/// are logged at the first answer's place, which the chat then shows. When the step failed, an
/// empty first answer (a round that only called tools) is taken back, and so is the step's message
/// when no answer is left for it. A first answer with text stays with its message.
pub(crate) fn end(end: ChatEnd) -> Result<(), AutomationError> {
    let ChatEnd { session, position, rounds, answer, model } = end;
    match answer {
        Some(text) => {
            let steps = tool_steps(&rounds);
            let written = cluaiz_api::handlers::chat::ingest_events::ingest_turn(&session, &steps, &[], None, Some(&text), position, &model);
            if written.is_empty() {
                return Err(unavailable(format!("the answer was not logged in `{session}`")));
            }
            Ok(())
        }
        None => {
            let store = store_for(&session);
            let log = store.read_shared(&session).map_err(unavailable)?;
            let slots = memory::transcript::transcript(&log.events);
            let retract = |pos: usize, event_id: &str| memory::NewEvent::new("message.retracted", json!({ "pos": pos, "retracts": event_id }));
            let mut taken = Vec::new();
            let answer = slots.get(&(position as u64));
            if let Some(slot) = answer.filter(|slot| slot.role == "assistant" && slot.text.trim().is_empty()) {
                taken.push(retract(position, &slot.event_id));
            }
            let answered = taken.is_empty() && answer.is_some_and(|slot| !slot.text.trim().is_empty());
            let asked = position.checked_sub(1).and_then(|pos| slots.get(&(pos as u64)).map(|slot| (pos, slot)));
            if let Some((pos, slot)) = asked.filter(|(_, slot)| !answered && slot.role == "user") {
                taken.push(retract(pos, &slot.event_id));
            }
            if taken.is_empty() {
                return Ok(());
            }
            store.append(&session, taken).map_err(unavailable)?;
            store.sync(&session).map_err(unavailable)
        }
    }
}
