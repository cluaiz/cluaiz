//! 💬 Chat Completions API Handler (`api/src/handlers/chat/mod.rs`)
//! Full OpenAI-compatible chat controller with streaming, multi-turn agent tool execution, and thinking filters.

pub mod admission;
pub mod agent_loop;
mod api_turn;
pub(crate) mod authorize;
pub(crate) mod background;
pub(crate) mod context_plan;
pub(crate) mod automations;
mod agent_tool;
pub mod ingest_events;
pub(crate) mod given;
mod listener;
mod written_calls;
mod live_ledger;
pub(crate) mod recall;
pub mod semantic;
mod stoppable;
pub mod non_streaming;
pub mod preflight;
mod processing;
pub(crate) mod project;
mod tool_budget;
pub mod tool_parser;
mod tool_turns;
mod turn_end;
pub mod turn_tools;
pub mod types;

use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

pub use tool_parser::{extract_tool_call, ExtractedToolCall};
pub use tool_turns::template_renders_tools;
pub use types::{
    ExternalChatRequest, ExternalMessage, MessageContent, TemporaryChatMode, DEFAULT_MAX_TOKENS,
};

/// `history: "engine"`: the chat's logged transcript goes in front of the new messages
pub(crate) fn engine_history(request: &mut types::ExternalChatRequest) {
    match request.storage.as_deref() {
        None | Some("engine") => {}
        // A preview writes nothing: it does not move the chat to another store
        Some("external") if request.preview => {}
        Some("external") => match request.session_id.as_deref() {
            Some(chat) => cluaiz_agents::memory::register_external(chat),
            None => tracing::warn!("⚠️ [Memory] storage \"external\" needs a session_id; nothing is kept"),
        },
        Some("none") => request.temporary_chat = Some(types::TemporaryChatMode::Lite),
        Some(other) => tracing::warn!("⚠️ [Memory] Unknown storage '{}' ignored (engine, external or none)", other),
    }
    match request.history.as_deref() {
        None | Some("client") => {}
        Some("engine") => match request.session_id.as_deref().filter(|_| request.temporary_chat.is_none()) {
            Some(chat) => {
                let mut messages = ingest_events::history_messages(chat);
                messages.append(&mut request.messages);
                request.messages = messages;
            }
            None => tracing::warn!("⚠️ [Memory] history \"engine\" needs a session_id (and not a temporary chat); using the messages sent"),
        },
        Some(other) => tracing::warn!("⚠️ [Memory] Unknown history '{}' ignored (client or engine)", other),
    }
}

/// The project a request works in: its `project_id`, else the project its chat was last used
/// in, when the caller may open that project. A chat that names a project is recorded with it (its header
/// and storage route).
pub(crate) fn request_project(request: &types::ExternalChatRequest) -> anyhow::Result<Option<Arc<cluaiz_agents::ProjectDirs>>> {
    let chat = request.session_id.as_deref().filter(|_| request.temporary_chat.is_none());
    let id = request.project_id.clone().or_else(|| chat.and_then(cluaiz_agents::memory::backends::config::route_of));
    let Some(id) = id else { return org_folder(request, chat) };
    if !opens_project(request, chat, &id)? {
        tracing::warn!("⚠️ [Projects] The caller has no project '{}'; the chat uses the open workspace", id);
        return Ok(None);
    }
    if let Some(chat) = chat.filter(|_| request.project_id.is_some() && !request.preview) {
        if cluaiz_agents::memory::backends::config::route_of(chat).as_deref() != Some(id.as_str()) {
            let remember = || -> anyhow::Result<()> {
                cluaiz_agents::memory::backends::config::set_route(chat, Some(&id))?;
                let change = cluaiz_agents::memory::HeaderChange { project_id: Some(Some(id.clone())), ..Default::default() };
                cluaiz_agents::memory::store_for(chat).set_header(chat, change)?;
                Ok(())
            };
            if let Err(e) = remember() {
                tracing::warn!("⚠️ [Projects] The chat's project was not recorded: {:#}", e);
            }
        }
    }
    match cluaiz_agents::workspace::projects::Projects::shared().dirs(&id)? {
        Some(dirs) => Ok(Some(Arc::new(dirs))),
        None => {
            tracing::warn!("⚠️ [Projects] No project '{}'; the chat uses the open workspace", id);
            Ok(None)
        }
    }
}

/// Where a chat of an organisation works that is in no project: in the team's folder or the user's own there, never
/// in Personal. A temporary chat has no header; it is of the organisation its user has open
fn org_folder(request: &types::ExternalChatRequest, chat: Option<&str>) -> anyhow::Result<Option<Arc<cluaiz_agents::ProjectDirs>>> {
    use cluaiz_agents::{memory::{directory, store_for}, workspace::{homes, projects::Projects}};
    let header = chat.map(|chat| store_for(chat).header(chat)).transpose()?.flatten();
    let (org, members) = match &header {
        Some(header) => (directory::org_of(header), if header.share.as_deref() == Some("members") { header.members.clone() } else { Vec::new() }),
        None if request.temporary_chat.is_some() => (directory::working_org(request.caller_user.as_deref().unwrap_or(directory::LOCAL_USER))?, Vec::new()),
        None => return Ok(None),
    };
    if directory::is_personal_org(&org) { return Ok(None); }
    let user = request.caller_user.clone().unwrap_or_else(|| header.as_ref().map_or(directory::LOCAL_USER, directory::owner_of).to_string());
    let Some(id) = homes::for_chat(&org, &members, &user)? else { return Ok(None) };
    let teams = members.into_iter().filter(|member| directory::is_team(member)).collect();
    Ok(Projects::shared().dirs(&id)?.map(|dirs| Arc::new(cluaiz_agents::ProjectDirs { teams, ..dirs })))
}

/// Whether the request's caller may open the project (`Project::role`). A request the Engine makes itself
/// (an agent of a chat) asks for the owner of its session. An id that is no project is not refused here.
fn opens_project(request: &types::ExternalChatRequest, chat: Option<&str>, id: &str) -> anyhow::Result<bool> {
    use cluaiz_agents::memory::{directory, store_for};
    let Some(found) = cluaiz_agents::workspace::projects::Projects::shared().get(id)? else { return Ok(true) };
    let caller = match (&request.caller_user, chat) {
        (Some(caller), _) => caller.clone(),
        (None, Some(chat)) => directory::owner_of(&store_for(chat).header(chat)?.unwrap_or_default()).to_string(),
        (None, None) => directory::LOCAL_USER.to_string(),
    };
    Ok(found.project.role(&caller)?.is_some())
}

/// A request that names a session the Engine did not make is refused (404), before anything is written:
/// session ids come only from `sessions.create`, also for `storage: "external"`. So is a session the
/// caller may not open (`directory::may_open`), with the same answer so its existence is not told. A
/// temporary chat (`temporary_chat`, or `storage: "none"`) keeps nothing, so its id is not checked. A
/// viewer of the session's organisation reads it but cannot chat in it (403, `read_only`), and nobody chats in
/// one that is locked (403, `locked`).
async fn unknown_session(request: &types::ExternalChatRequest) -> Option<Response> {
    let chat = request.session_id.clone().filter(|_| request.temporary_chat.is_none() && request.storage.as_deref() != Some("none"))?;
    let lookup = chat.clone();
    let caller = request.caller_user.clone();
    let known = tokio::task::spawn_blocking(move || {
        use cluaiz_agents::memory::{directory, lock};
        let store = cluaiz_agents::memory::store_for(&lookup);
        Ok::<Result<(bool, bool), String>, anyhow::Error>(match store.header(&lookup)? {
            Some(header) => {
                // A request the Engine makes itself (an agent of a chat) is for the owner of its session
                let user = caller.unwrap_or_else(|| directory::owner_of(&header).to_string());
                let _ = directory::ensure_user(&user);
                if let Some(bar) = lock::of(&header, &user).filter(|_| directory::access_behind_lock(&header, &user).is_some()) { return Ok(Err(bar.thing.to_string())); }
                lock::used(&header, &user);
                Ok((directory::may_open(&header, &user), directory::may_write(&header, &user)))
            }
            None => Ok((store.last_seq(&lookup)? > 0, true)),
        })
    })
    .await;
    let known = match known {
        Ok(Ok(Err(thing))) => {
            let error = json!({ "error": { "message": format!("Session '{chat}' is locked: open '{thing}' with `lock.open`"), "type": "permission_error", "code": "locked", "thing": thing } });
            return Some((StatusCode::FORBIDDEN, Json(error)).into_response());
        }
        Ok(Ok(Ok(may))) => Ok(Ok(may)),
        Ok(Err(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    };
    if matches!(known, Ok(Ok((true, false)))) {
        let error = json!({ "error": { "message": format!("Session '{chat}' is read-only for you (viewer)"), "type": "permission_error", "code": "read_only" } });
        return Some((StatusCode::FORBIDDEN, Json(error)).into_response());
    }
    let known = known.map(|r| r.map(|(open, _)| open));
    let missing = matches!(known, Ok(Ok(false)));
    let message = match known {
        Ok(Ok(true)) => return None,
        Ok(Ok(false)) => format!("No session '{chat}'. Make one with sessions.create and use the id it returns"),
        Ok(Err(e)) => format!("The session store could not be read for '{chat}': {e:#}"),
        Err(_) => "The session lookup failed".to_string(),
    };
    let (status, code) = if missing { (StatusCode::NOT_FOUND, "session_not_found") } else { (StatusCode::SERVICE_UNAVAILABLE, "session_store_unavailable") };
    Some((status, Json(json!({ "error": { "message": message, "type": "invalid_request_error", "code": code } }))).into_response())
}

/// The HTTP route: the caller the auth middleware found becomes the request's user
pub async fn chat_route(
    State(state): State<Arc<AppState>>,
    caller: Option<axum::extract::Extension<crate::auth::Caller>>,
    Json(mut request): Json<types::ExternalChatRequest>,
) -> Response {
    request.caller_user = Some(caller.map_or(crate::auth::Caller::Owner, |axum::extract::Extension(c)| c).user());
    chat_completions(State(state), Json(request)).await
}

/// POST /v1/chat/completions (Full OpenAI-compatible endpoint)
pub async fn chat_completions(
    State(state): State<Arc<AppState>>,
    Json(request): Json<types::ExternalChatRequest>,
) -> Response {
    crate::handlers::embedding_index::touch_chat();
    if let Some(refused) = unknown_session(&request).await {
        return refused;
    }
    let project = match request_project(&request) {
        Ok(project) => project,
        Err(error) => return preflight::error_response(&request, "project", format!("The project store could not be read: {error}"), "server_error", Some("project_unavailable")),
    };
    cluaiz_agents::ToolsEngine::in_project(project, chat_completions_in(state, request)).await
}

/// The model's turn for a request (None for a provider's model, which does not use it), or HTTP 429
/// `busy` with Retry-After when the queue is full or the wait reached `serving.queue_timeout_seconds`
async fn admit(state: &AppState, request: &types::ExternalChatRequest) -> Result<Option<admission::Turn>, Response> {
    if request.within_turn || crate::providers::target_for_model(request.model.as_deref()).is_some() {
        return Ok(None);
    }
    let serving = cluaiz_core::Settings::current().serving;
    let org = match request.session_id.clone() {
        Some(session) => tokio::task::spawn_blocking(move || {
            cluaiz_agents::memory::store_for(&session).header(&session).ok().flatten().map(|h| cluaiz_agents::memory::directory::org_of(&h).to_string())
        })
        .await
        .ok()
        .flatten()
        .unwrap_or_default(),
        None => String::new(),
    };
    // The model the turn will load: its own, else the chat slot's (a switch waits for the running turns)
    let model = match request.model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        Some(model) => model.to_string(),
        None => state.permission_schema.read().await.active_slots.get("chat_slot").and_then(|slot| slot.model_id.clone()).unwrap_or_default(),
    };
    match admission::CHAT.enter_unless(&org, &model, (&serving).into(), request.turn_cancel.clone()).await {
        Ok(turn) => {
            admission::ADMITTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(Some(turn))
        }
        Err(why) => {
            if why != admission::Busy::Cancelled {
                admission::BUSY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            let retry = serving.queue_timeout_seconds.clamp(1, 60);
            let message = match why {
                admission::Busy::Full => "The model is busy and its queue is full; retry later",
                admission::Busy::Waited => "The model stayed busy for the whole queue wait; retry later",
                admission::Busy::Cancelled => "The request was stopped while it waited for the model",
            };
            let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": { "message": message, "type": "rate_limit_error", "code": "busy" } }))).into_response();
            response.headers_mut().insert(axum::http::header::RETRY_AFTER, axum::http::HeaderValue::from(retry));
            Err(response)
        }
    }
}

async fn chat_completions_in(state: Arc<AppState>, mut request: types::ExternalChatRequest) -> Response {
    engine_history(&mut request);
    if request.messages.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": {
                    "message": "Messages array cannot be empty",
                    "type": "invalid_request_error"
                }
            })),
        )
            .into_response();
    }

    let req_id = format!("chatcmpl-{}", uuid::Uuid::new_v4().simple());
    // The loaded model answers one turn at a time: wait for it (or get `busy`) before any work on it
    let turn = match admit(&state, &request).await {
        Ok(turn) => turn,
        Err(busy) => return busy,
    };
    if request.stream && request.return_progress {
        return processing::stream_with_progress(state, request, req_id, turn).await;
    }

    let mut ctx =
        match preflight::PreparedChatContext::prepare(&state, &request, &req_id, None)
            .await
        {
            Ok(c) => c,
            Err(early_response) => return early_response,
        };
    ctx.admission = turn;

    // Model is loaded (or reused) inside preflight, before token budgets are computed
    let max_tokens = ctx.validated_max_tokens.unwrap_or(DEFAULT_MAX_TOKENS);
    let initial_dispatch = ctx.dispatch(&state.host, None, max_tokens).await;

    if request.stream {
        agent_loop::execute_streaming_loop(state, request, ctx, initial_dispatch).await
    } else {
        non_streaming::execute_non_streaming(state, request, ctx, initial_dispatch).await
    }
}
