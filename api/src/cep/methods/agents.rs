//! `agents.*`: agents inside a session (`cluaiz_agents::memory::agents`). Each agent has its own
//! conversation, a session `<session>/agents/<name>` in the session's folder; `agents.run` sends it a
//! message through the chat pipeline with its `AGENT.md` as the system prompt, after the
//! organisation's and the session's rules, and records the run in the parent session.

use super::sessions::{gate, gate_write, user_of};
use crate::cep::CallCtx;
use axum::extract::State;
use axum::Json;
use cluaiz_agents::memory::agents::{self, AgentDef};
use cluaiz_agents::memory::{directory, events, store_for, transcript, HeaderChange, NewEvent};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

/// Largest answer read back from the chat pipeline
const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;
/// The `role` of an agent that the Engine made for background jobs. Its `description` is its readable name
pub(crate) const JOB_ROLE: &str = "job";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListParams {
    /// The session (or an agent's session, for its own agents)
    session_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentParams {
    /// The session the agent is in
    session_id: String,
    /// The agent: its name, or `raman/researcher` for an agent inside another
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetParams {
    /// The session the agent is in
    session_id: String,
    /// The agent: its name, or `raman/researcher` for an agent inside another (made when new)
    name: String,
    /// What it does, in one line (the main agent reads it to pick an agent)
    #[serde(default)]
    description: Option<String>,
    /// A short job label kept in the agent's AGENT.md (`cto`); empty removes it
    #[serde(default)]
    role: Option<String>,
    /// Installed model id or `<provider>/<model>`; empty: the model of the request that runs it
    #[serde(default)]
    model: Option<String>,
    /// `"all"` (default), `"none"`, or a list of tool ids
    #[serde(default)]
    tools: Option<Value>,
    /// Skill names kept in the agent's AGENT.md and returned by `agents.get`
    #[serde(default)]
    skills: Option<Vec<String>>,
    /// Agents of the same session it may call
    #[serde(default)]
    agents: Option<Vec<String>>,
    /// The system prompt ("You are Raman, the CTO assistant …")
    #[serde(default)]
    instructions: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunParams {
    /// The session the agent is in
    session_id: String,
    /// The agent: its name, or `raman/researcher`
    name: String,
    /// What the agent is asked
    message: String,
    /// Most tokens of the answer
    #[serde(default)]
    max_tokens: Option<u32>,
}

fn def_json(def: &AgentDef, session: &str, path: &str) -> Value {
    let mut value = serde_json::to_value(def).unwrap_or(Value::Null);
    value["instructions"] = json!(def.instructions);
    value["session_id"] = json!(agents::agent_session(session, path));
    value
}

pub(super) fn check_path(name: &str) -> Result<(), CepError> {
    if agents::valid_path(name) {
        Ok(())
    } else {
        Err(CepError::invalid_params("`name` is letters, digits, _ or -, or names inside other agents joined by /", Vec::new(), None))
    }
}

fn not_found(name: &str) -> CepError {
    CepError::not_found("agent_not_found", format!("No agent '{name}' in this session"))
}

/// A model by exactly this name can be loaded here. The chat pipeline would answer with its own error
/// for a missing one, but only after a job or a call has started.
pub(super) fn installed(model: &str) -> Result<(), CepError> {
    match crate::utils::slots::resolve_model_by_id(model) {
        Some(_) => Ok(()),
        None => Err(CepError::not_found("model_not_found", "This model is not installed")),
    }
}

fn failed(e: impl std::fmt::Display) -> CepError {
    tracing::warn!("⚠️ [Agents] {}", e);
    CepError::unavailable("session_store_unavailable", format!("The session store could not be used: {e}"))
}

/// The rules sent before an agent's own: the organisation's, then the session's
fn rules_for(session: &str) -> Result<String, CepError> {
    let header = store_for(session).header(session).map_err(failed)?.unwrap_or_default();
    let org = directory::org_of(&header);
    let mut parts = Vec::new();
    for text in [Some(directory::org_rules(&org).map_err(failed)?), std::fs::read_to_string(cluaiz_core::EnvironmentManager::current().session_dir(session).join("AGENTS.md")).ok()].into_iter().flatten() {
        if !text.trim().is_empty() {
            parts.push(text.trim().to_string());
        }
    }
    Ok(parts.join("\n\n"))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let raman = json!({ "name": "raman", "description": "CTO assistant", "role": "cto", "model": "qwen3-4b-gguf-Q4_K_M", "instructions": "You are Raman, the CTO assistant. Answer short.", "session_id": "s1/agents/raman" });
    registry
        .add(
            "agents.list",
            Meta::new(Scope::Read, "The agents of a session (or of an agent, for its own agents)").example(json!({ "session_id": "s1" }), json!({ "agents": [raman.clone()] })),
            |_: CallCtx, call: Call, p: ListParams| async move {
                gate(&call, &p.session_id).await?;
                let session = p.session_id;
                let list = tokio::task::spawn_blocking(move || agents::list(&session).map(|list| list.iter().map(|d| def_json(d, &session, &d.name)).collect::<Vec<_>>()))
                    .await
                    .map_err(|_| CepError::internal("agents.list"))?.map_err(failed)?;
                Ok(json!({ "agents": list }))
            },
        )
        .add(
            "agents.get",
            Meta::new(Scope::Read, "One agent of a session: its AGENT.md fields and system prompt")
                .error(-32004, "agent_not_found", "No such agent in the session")
                .example(json!({ "session_id": "s1", "name": "raman" }), raman.clone()),
            |_: CallCtx, call: Call, p: AgentParams| async move {
                check_path(&p.name)?;
                gate(&call, &p.session_id).await?;
                agents::get(&p.session_id, &p.name).map_err(failed)?.map(|d| def_json(&d, &p.session_id, &p.name)).ok_or_else(|| not_found(&p.name))
            },
        )
        .add(
            "agents.set",
            Meta::new(Scope::Write, "Makes an agent in a session, or changes the fields sent; its conversation is a session inside the session")
                .error(-32602, "invalid_params", "The name is not valid, or a new agent has no instructions")
                .error(-32004, "session_not_found", "No session with this id: make one with sessions.create")
                .example(json!({ "session_id": "s1", "name": "raman", "description": "CTO assistant", "instructions": "You are Raman, the CTO assistant. Answer short." }), raman.clone()),
            |_: CallCtx, call: Call, p: SetParams| async move {
                check_path(&p.name)?;
                gate_write(&call, &p.session_id).await?;
                let user = user_of(&call);
                tokio::task::spawn_blocking(move || {
                    let leaf = p.name.rsplit('/').next().unwrap_or(&p.name).to_string();
                    // An agent inside another needs that agent first
                    if let Some((outer, _)) = p.name.rsplit_once('/') {
                        if agents::get(&p.session_id, outer).map_err(failed)?.is_none() {
                            return Err(not_found(outer));
                        }
                    }
                    let existing = agents::get(&p.session_id, &p.name).map_err(failed)?;
                    let mut def = existing.clone().unwrap_or(AgentDef { name: leaf, ..Default::default() });
                    if let Some(v) = p.description {
                        def.description = v;
                    }
                    if let Some(v) = p.role {
                        def.role = Some(v).filter(|r| !r.is_empty());
                    }
                    if let Some(v) = p.model {
                        def.model = Some(v).filter(|m| !m.is_empty());
                    }
                    if let Some(v) = p.tools {
                        def.tools = Some(v);
                    }
                    if let Some(v) = p.skills {
                        def.skills = v;
                    }
                    if let Some(v) = p.agents {
                        def.agents = v;
                    }
                    if let Some(v) = p.instructions {
                        def.instructions = v;
                    }
                    if def.instructions.trim().is_empty() {
                        return Err(CepError::invalid_params("An agent needs `instructions` (its system prompt)", Vec::new(), None));
                    }
                    save(&p.session_id, &p.name, &def, &def.name, user)?;
                    Ok(def_json(&def, &p.session_id, &p.name))
                })
                .await
                .map_err(|_| CepError::internal("agents.set"))?
            },
        )
        .add(
            "agents.delete",
            Meta::new(Scope::Write, "Deletes an agent: its AGENT.md, its conversation and the agents inside it")
                .error(-32004, "agent_not_found", "No such agent in the session")
                .example(json!({ "session_id": "s1", "name": "raman" }), json!({ "deleted": "s1/agents/raman" })),
            |_: CallCtx, call: Call, p: AgentParams| async move {
                check_path(&p.name)?;
                gate_write(&call, &p.session_id).await?;
                tokio::task::spawn_blocking(move || {
                    if agents::get(&p.session_id, &p.name).map_err(failed)?.is_none() {
                        return Err(not_found(&p.name));
                    }
                    let id = agents::agent_session(&p.session_id, &p.name);
                    super::memory::delete_session(&id, Some(cluaiz_core::DeleteMode::Permanent))?;
                    Ok(json!({ "deleted": id }))
                })
                .await
                .map_err(|_| CepError::internal("agents.delete"))?
            },
        )
        .add(
            "agents.run",
            Meta::new(Scope::Exec, "Sends an agent a message: it answers in its own conversation, with its AGENT.md as the system prompt after the organisation's and the session's rules; the run is recorded in the session")
                .error(-32004, "agent_not_found", "No such agent in the session")
                .example(
                    json!({ "session_id": "s1", "name": "raman", "message": "Which database for the reports?" }),
                    json!({ "name": "raman", "session_id": "s1/agents/raman", "answer": "Postgres: the reports need joins.", "model": "qwen3-4b-gguf-Q4_K_M", "usage": { "prompt_tokens": 210, "completion_tokens": 9 } }),
                ),
            |ctx: CallCtx, call: Call, p: RunParams| async move {
                check_path(&p.name)?;
                gate_write(&call, &p.session_id).await?;
                let (session, name) = (p.session_id.clone(), p.name.clone());
                tokio::task::spawn_blocking(move || match agents::get(&session, &name).map_err(failed)? { None => take_kept(&session, &name).map(drop), Some(_) => Ok(()) })
                    .await.map_err(|_| CepError::internal("agents.run"))??;
                run(ctx.state.clone(), p.session_id, p.name, p.message, p.max_tokens, events::user_author(&user_of(&call)), None).await
            },
        );
}

/// Writes the agent and the header of its own session, which belongs where the chat belongs
fn save(session: &str, path: &str, def: &AgentDef, title: &str, user: String) -> Result<(), CepError> {
    agents::save(session, path, def).map_err(failed)?;
    let id = agents::agent_session(session, path);
    let parent = store_for(session).header(session).map_err(failed)?.unwrap_or_default();
    let change = HeaderChange {
        title: Some(Some(title.to_string())),
        kind: Some(Some("agent".into())),
        parent: Some(Some(session.to_string())),
        owner: Some(Some(parent.owner.clone().unwrap_or(user))),
        org_id: Some(Some(directory::org_of(&parent))),
        share: Some(parent.share.clone()),
        members: Some(parent.members.clone()),
        ..Default::default()
    };
    store_for(&id).set_header(&id, change).map_err(failed)?;
    Ok(())
}

/// A new agent for background jobs. `label` is its readable name
pub(super) fn make_worker(session: &str, name: &str, label: &str, model: &str, user: String) -> Result<(), CepError> {
    let def = AgentDef {
        name: name.to_string(),
        description: label.to_string(),
        role: Some(JOB_ROLE.into()),
        model: Some(model.to_string()),
        instructions: cluaiz_core::prompts::text("voice.worker"),
        ..Default::default()
    };
    save(session, name, &def, label, user)
}

/// Puts an agent that is kept in the folders of a chat (`.agents/agents/<id>/AGENT.md` of its project, team or
/// organisation, or of its owner) into the chat when it is first asked. From then on the chat has its own copy, with
/// its conversation: a later change of the kept one does not change what was said here. False: there is none
pub(crate) fn take_kept(session: &str, id: &str) -> Result<bool, CepError> {
    use cluaiz_agents::workspace::{homes, projects::Projects, Workspace};
    if session.contains("/agents/") { return Ok(false); }
    let header = store_for(session).header(session).map_err(failed)?.unwrap_or_default();
    let owner = directory::owner_of(&header).to_string();
    let members = if header.share.as_deref() == Some("members") { &header.members[..] } else { &[] };
    let place = match &header.project_id {
        Some(project) => Some(project.clone()),
        None => homes::for_chat(&directory::org_of(&header), members, &owner).map_err(failed)?,
    };
    let folder = place.map(|id| Projects::shared().get(&id)).transpose().map_err(failed)?.flatten().map_or_else(Projects::default_root, |found| found.work_dir);
    let workspace = Workspace::for_folder_as(&folder, &[], &owner);
    let Some(file) = workspace.agents.iter().find(|file| file.id == id) else { return Ok(false) };
    let title = if file.def.name.is_empty() { id } else { &file.def.name };
    save(session, id, &file.for_chat(), title, owner)?;
    Ok(true)
}

/// The agents directly in the chat
pub(super) fn all(session: &str) -> Result<Vec<AgentDef>, CepError> {
    agents::list(session).map_err(failed)
}

pub(super) fn known(session: &str, name: &str) -> Result<AgentDef, CepError> {
    agents::get(session, name).map_err(failed)?.ok_or_else(|| not_found(name))
}

/// An agent, and its conversation with `message` as the next question: its rules, then what was said
pub(super) fn ask(session: &str, name: &str, message: &str) -> Result<(AgentDef, Value), CepError> {
    let def = known(session, name)?;
    let id = agents::agent_session(session, name);
    let store = store_for(&id);
    let log = store.read_shared(&id).map_err(failed)?;
    // A message over 8 KB is a blob reference in the log: read its text back
    let events = crate::handlers::chat::ingest_events::with_blob_texts(store.as_ref(), &id, &log.events);
    let rules = rules_for(session)?;
    let system = if rules.is_empty() { def.instructions.clone() } else { format!("{rules}\n\n{}", def.instructions) };
    let mut messages = vec![json!({ "role": "system", "content": system })];
    messages.extend(transcript::transcript(&events).into_values().filter(|m| m.role != "system").map(|m| json!({ "role": m.role, "content": m.text })));
    messages.push(json!({ "role": "user", "content": message }));
    let mut body = json!({ "messages": messages, "session_id": id });
    if def.tools.as_ref().and_then(Value::as_str) == Some("none") {
        body["tool_choice"] = json!("none");
        body["tool_search"] = json!(false);
    }
    Ok((def, body))
}

/// Runs agent `name` of `session` with `message`: it answers in its own conversation, with its
/// AGENT.md as the system prompt after the organisation's and the session's rules. The parent
/// session records who asked (`asker`, an event author) and the answer, and one `agent_run` activity
/// line is written. Used by CEP `agents.run` and by the main model's `agent_run` tool.
pub(crate) async fn run(
    state: std::sync::Arc<crate::AppState>,
    session: String,
    name: String,
    message: String,
    max_tokens: Option<u32>,
    asker: Value,
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Value, CepError> {
    let (parent, path, question) = (session.clone(), name.clone(), message.clone());
    let (def, mut body) = tokio::task::spawn_blocking(move || ask(&parent, &path, &question))
        .await
        .map_err(|_| CepError::internal("agents.run"))??;
    let id = agents::agent_session(&session, &name);
    body["stream"] = json!(false);
    // No model of its own: the asking model's (so the main model's turn is not unloaded mid-call)
    if let Some(model) = def.model.as_deref().or_else(|| asker["model"].as_str().filter(|m| !m.is_empty())) {
        body["model"] = json!(model);
    }
    if let Some(max) = max_tokens {
        body["max_tokens"] = json!(max);
    }
    // `caller_user` stays None (internal): the caller was already checked on the parent session, and
    // the agent's session carries the parent's owner and sharing
    let mut request: crate::handlers::chat::types::ExternalChatRequest =
        serde_json::from_value(body).map_err(|e| CepError::invalid_params(format!("the agent's request is not valid: {e}"), Vec::new(), None))?;
    // Asked by a model (its `agent_run` tool): it runs inside that model's turn, which holds the model
    request.within_turn = asker.get("agent").is_some();
    request.turn_cancel = stop;
    let started = std::time::Instant::now();
    let response = crate::handlers::chat::chat_completions(State(state), Json(request)).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), MAX_ANSWER_BYTES).await.map_err(|_| CepError::internal("agents.run"))?;
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if !status.is_success() {
        let message = answer["error"]["message"].as_str().unwrap_or("the model did not answer").to_string();
        return Err(CepError::unavailable("agent_failed", message));
    }
    let text = answer["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let model = answer["model"].as_str().unwrap_or_default().to_string();
    let ms = started.elapsed().as_millis() as u64;
    let (said, used, asked_name) = (text.clone(), model.clone(), name.clone());
    tokio::task::spawn_blocking(move || {
        let store = store_for(&session);
        let asked = NewEvent::new("agent.asked", json!({ "agent": name, "session": agents::agent_session(&session, &name), "text": message })).by(asker);
        let answered = NewEvent::new("agent.answered", json!({ "agent": name, "session": agents::agent_session(&session, &name), "text": said })).by(events::agent_author(&name, &used));
        let _ = store.append(&session, vec![asked, answered]);
        let _ = store.sync(&session);
        cluaiz_agents::memory::activity::record(json!({ "kind": "agent_run", "session": session, "agent": name, "model": used, "ms": ms }));
    })
    .await
    .map_err(|_| CepError::internal("agents.run"))?;
    Ok(json!({ "name": asked_name, "session_id": id, "answer": text, "model": model, "usage": answer["usage"] }))
}

#[cfg(test)]
#[path = "test_agent_org_rules.rs"]
mod org_rule_tests;

