use super::context_plan;
use super::types::{ExternalChatRequest, TemporaryChatMode};
use crate::state::AppState;
use crate::utils::prepare_authorized_media;
use axum::response::IntoResponse;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

mod model;
mod history;
mod tools;
mod turn_parts;
#[allow(unused_imports)]
use turn_parts::*;
pub use turn_parts::{context_report, media_continuation, record_interruption, record_turn, tool_event, TurnMemory, FINAL_ANSWER_PIVOT};

pub struct PreparedChatContext {
    /// The loaded model's turn for this request (`admission`); held until the context is dropped,
    /// at the end of the answer
    pub admission: Option<super::admission::Turn>,
    pub request_id: String,
    /// The request's session_id: the saved KV on disk is kept per session
    pub chat_id: Option<String>,
    pub target_slot: String,
    pub resolved_model_name: String,
    pub active_model_path: Option<PathBuf>,
    pub dynamic_context_limit: usize,
    pub n_ctx_limit: usize,
    pub chat_tmpl: Option<String>,
    /// Tool results go in as `tool` messages (the template has a tool role, or tools are native)
    pub tool_role: bool,
    /// Tools go to the model's template (`tools` in the envelope), not inline
    pub native_tools: bool,
    /// The tool the Engine loaded before the model answered (`auto_load`), as this turn's first step
    pub auto_loaded: Option<cluaiz_agents::RecordedStep>,
    /// The first prompt of the turn: `json_prompt` with the `auto_load` step, if any
    pub start_prompt: String,
    pub dyn_think_start: Option<String>,
    pub dyn_think_end: Option<String>,
    pub active_think_mode: String,
    pub active_reasoning_effort: cluaiz_core::ThinkingBudget,
    pub reasoning_budget_message: Option<String>,
    pub validated_max_tokens: Option<usize>,
    local_context: cluaiz_runtime::GenerationContext,
    pub skip_brain: bool,
    /// Request sampler values (llama.cpp names, null = not sent): the engine falls back to
    /// user settings, then model defaults, then llama.cpp defaults
    pub samplers: cluaiz_core::SamplerDefaults,
    /// OpenAI `logit_bias` (token id, bias), checked; also sent with a media turn's tool steps
    pub logit_bias: Vec<(i32, f32)>,
    /// The approval mode of this request's tool calls: the request's `approval_mode`, never looser
    /// than the global mode. Lives only in this request, so no other chat or caller gets it
    pub approval_mode: &'static str,
    pub system_prompt_chars: usize,
    pub history_chars: usize,
    pub user_prompt_chars: usize,
    pub active_tool_ids: Vec<String>,
    /// Tools bound to the chat (already in the prompt), which `find_tools` does not offer again
    pub loaded_tool_ids: Vec<String>,
    /// Characters `load_tool` results may use; None when the model was not given the tool meta-tools
    pub tool_load_room: Option<usize>,
    /// Functions the client runs itself (OpenAI `tools` of type "function"): a call to one is
    /// returned to the client as `tool_calls` instead of being run here
    pub client_tools: Vec<String>,
    /// Tools of layers outside the Engine (Automation's automations) that fit this message and were
    /// offered; a call to one runs in that layer
    pub extension_tools: Vec<super::automations::OfferedTool>,
    /// `agent_run` was offered: the chat's session has agents the model may give a task to
    pub agent_tool: bool,
    /// Chat id and key of the current user message, for recording this turn in the chat's
    /// ledger (None for private chats and requests without a session)
    pub ledger_turn: Option<(String, String)>,
    /// Conversation and key of the current user message for a request without a session id,
    /// whose ledger is kept in memory only (`live_ledger`)
    pub live_turn: Option<(u64, String)>,
    /// The tool hint put in front of the current user message
    pub tool_hint: String,
    /// What the Engine chose about tools for this request (the tools part of `context_report`)
    pub tools_report: serde_json::Value,
    /// Where the time before the first token went (`timing` of `context_report`)
    pub timing: serde_json::Value,
    /// The plan of the prompt (the plan part of `context_report`)
    pub plan_report: serde_json::Value,
    /// Messages the client request carried (the answer is logged after them)
    pub message_count: usize,
    /// The memory meta-tools (recall, open_memory, remember) were offered
    pub memory_tools: bool,
    /// Pinned notes in this chat's system prompt (kept in its ledger)
    pub z0_note_ids: Vec<String>,
    /// The request's context policy (settings with its `context_policy` on top)
    pub policy: cluaiz_context::Policy,
    /// The app's end user the notes belong to (request `user`), None for the Engine's own user
    pub user: Option<String>,
    /// The user who asked: the request's caller, or the owner of an agent's session. None: not known
    /// (an agent of a chat that several people share)
    pub asked_by: Option<String>,
    /// The workspace's agent files, for `read_item` (None: the chat got none of them)
    pub project: Option<Arc<cluaiz_agents::workspace::Workspace>>,
    /// `read_item` was offered
    pub project_read: bool,
    /// `http_request` was offered for the project's saved APIs, without its plugin
    pub api_call: bool,
    /// The project's items this message got whole (kept in the ledger, not sent twice)
    pub project_sent: Vec<String>,
    /// Keeps idle-time jobs away until the request ends
    _foreground: super::background::Foreground,
    /// A provider's model (providers.json) answers instead of a loaded one
    pub provider: Option<Arc<crate::providers::ProviderRun>>,
    pub json_prompt: String,
    pub prepared_media: Option<cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>>,
    media_lease: Option<cluaiz_runtime::media_admission::MediaLease>,
    pub request_settings: cluaiz_core::ActiveUserSettings,
    pub cancel_signal: Arc<std::sync::atomic::AtomicBool>,
    pub progress: Option<cluaiz_core::processing::ProcessingReporter>,
    pub skip_reasoning: Arc<std::sync::atomic::AtomicBool>,
    pub initial_user_query: String,
    pub send_telemetry: bool,
    /// The client sent `stream_options.include_usage: true`: send the usage chunk at the end
    pub include_usage: bool,
    /// When the model was ready (after any load): TTFT and total time count from here
    pub start_time: std::time::Instant,
    /// Time spent loading the model for this request (0 when it was already loaded)
    pub model_load_ms: u128,
}

/// Error reply in the shape the client asked for (SSE chunk + [DONE] when streaming, JSON otherwise).
pub(super) fn error_response(
    request: &ExternalChatRequest,
    request_id: &str,
    message: String,
    error_type: &str,
    code: Option<&str>,
) -> axum::response::Response {
    error_response_with_param(request, request_id, message, error_type, code, None)
}

/// `error_response` with OpenAI's `param`: the request field the error is about
pub(super) fn error_response_with_param(
    request: &ExternalChatRequest,
    request_id: &str,
    message: String,
    error_type: &str,
    code: Option<&str>,
    param: Option<&str>,
) -> axum::response::Response {
    let details = if error_type == "permission_error" {
        serde_json::from_str::<serde_json::Value>(&message).ok()
    } else {
        None
    };
    let message = details
        .as_ref()
        .and_then(|value| value.get("message"))
        .and_then(|value| value.as_str())
        .unwrap_or(&message)
        .to_owned();
    let mut error = json!({ "message": message, "type": error_type, "code": code });
    if let Some(param) = param {
        error["param"] = json!(param);
    }
    if let Some(details) = details {
        error["details"] = details;
    }
    if request.stream {
        let err_id = request_id.to_string();
        let stream = async_stream::stream! {
            let err_chunk = json!({
                "id": err_id,
                "error": error
            });
            yield Ok::<_, std::convert::Infallible>(axum::response::sse::Event::default().data(err_chunk.to_string()));
            yield Ok::<_, std::convert::Infallible>(axum::response::sse::Event::default().data("[DONE]"));
        };
        return axum::response::sse::Sse::new(stream).into_response();
    }
    let status = if code == Some("media_busy") || code == Some("insufficient_memory") {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    } else if error_type == "permission_error" {
        axum::http::StatusCode::FORBIDDEN
    } else if error_type == "provider_error" {
        // The provider refused or failed the request (its own message says why)
        axum::http::StatusCode::BAD_GATEWAY
    } else if error_type == "engine_error" || error_type == "engine_load_error" {
        axum::http::StatusCode::INTERNAL_SERVER_ERROR
    } else {
        axum::http::StatusCode::BAD_REQUEST
    };
    (
        status,
        axum::response::Json(json!({
            "error": error
        })),
    )
        .into_response()
}

impl PreparedChatContext {
    pub async fn prepare(
        state: &Arc<AppState>,
        request: &ExternalChatRequest,
        request_id: &str,
        progress: Option<cluaiz_core::processing::ProcessingReporter>,
    ) -> Result<Self, axum::response::Response> {
        let model::ResolveModelStep { preflight_started, foreground, send_telemetry, include_usage, target_slot, provider, logit_bias, approval_mode, active_model_path, resolved_model_name, media_lease, settings, is_gguf, document_images, model_load_ms, registry_ms, start_time, after_load, dynamic_context_limit, chat_tmpl, dyn_think_start, dyn_think_end } = model::resolve_model(state, request, request_id, &progress).await?;
        let history::PrepareHistoryStep { asked_by, validated_max_tokens, skip_brain, ledger_chat, live_conversation, ledger, mut tool_ids_to_compile, inline_tool_ids, history_mode, policy, native_tools, tool_role, render_ms, mut augmented_messages, mut origin, note_user, z0_note_ids, z0_notes, block_notes, project, project_text, ingest_ms, current_turn_key, earlier_keys } = history::prepare_history(state, request, request_id, &provider, dynamic_context_limit, &chat_tmpl, &resolved_model_name).await?;

        let tools::ChooseToolsStep { tool_choice, client_tools, initial_user_query, previous_user_query, before_tools, n_ctx_limit, answer_reserve, thinks, open_task, matcher_ms, project_read, memory_tools, remember_tool, extension_tools, agent_tool, api_call, system_tools, template_tools, hint, tool_load_room, auto_loaded, tools_report, after_tools } = tools::choose_tools(state, request, request_id, &mut tool_ids_to_compile, &inline_tool_ids, dynamic_context_limit, &dyn_think_start, &augmented_messages, history_mode, &ledger, &ledger_chat, &policy, &provider, is_gguf, &project, native_tools, &asked_by).await?;

        // Not part of `turn_block` below: the note is true only now, so later turns do not get it
        let front = context_plan::noted(request.turn_note.as_deref(), &hint);
        context_plan::inject(&mut augmented_messages, &mut origin, &front, &system_tools);

        // The plan of the final prompt. When the history uses most of the room, the chat's
        // ledger gives back old tool hints and old tool results (batched, at least
        // clear_at_least tokens) and the prompt is rendered again; the engine still drops the
        // oldest turns when the history does not fit after that.
        let count_started = std::time::Instant::now();
        let mut plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
        let count_ms = count_started.elapsed().as_millis() as u64;
        let mut compaction = None;
        if let (Some(chat), Some(saved), Ok(planned)) = (&ledger_chat, &ledger, &plan) {
            if planned.needs_compaction {
                let clear_at_least = (n_ctx_limit / 10).max(512);
                // Down to compact_to_pct of the room, and at least what does not fit
                let over: usize = planned.dropped.iter().map(|d| d.tokens).sum::<usize>().max(
                    planned.used.saturating_sub(planned.available * policy.compact_to_pct as usize / 100),
                );
                let count_one = |text: &str| context_plan::count(&state.host, &[text]).0[0];
                if let Some((compacted, report)) =
                    context_plan::compact(saved, &earlier_keys, &count_one, clear_at_least, over, &policy)
                {
                    tracing::info!(
                        "🗜️ [Context] Compacted chat {}: {} tokens freed ({} tool hints, {} tool results)",
                        chat, report.freed_tokens, report.blocks_removed, report.results_cleared
                    );
                    // A preview reports the compaction without making it
                    // What the chat got before may be gone from the history now
                    let mut compacted = compacted;
                    compacted.project_sent.clear();
                    if !request.preview {
                        cluaiz_agents::ChatLedger::put(chat, compacted.clone());
                        if !report.unloaded_tools.is_empty() {
                            cluaiz_agents::SessionToolManager::update_session_tools(chat, Vec::new(), report.unloaded_tools.clone());
                        }
                    }
                    let again =
                        context_plan::render_history(&request.messages, Some(&compacted), tool_role, history_mode, policy.recent_turns_min, provider.as_ref().map(|run| &run.target));
                    augmented_messages = again.messages;
                    origin = again.origin;
                    if !request.plain_prompt {
                        context_plan::ask_before(&mut augmented_messages, &mut origin);
                    }
                    context_plan::inject(&mut augmented_messages, &mut origin, "", &project_text);
                    context_plan::inject(&mut augmented_messages, &mut origin, "", &super::recall::notes_system(&z0_notes));
                    context_plan::inject(&mut augmented_messages, &mut origin, "", request.turn_instruction.as_deref().unwrap_or_default());
                    context_plan::inject(&mut augmented_messages, &mut origin, &front, &system_tools);
                    plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
                    compaction = Some(report);
                }
            }
        }
        // Auto-recall: earlier messages the prompt does not show, when they fit this message. The
        // record goes in front of the current message and is kept with the turn (like the hint).
        let mut turn_block = hint.clone();
        let mut recall_report = serde_json::Value::Null;
        let recall_started = std::time::Instant::now();
        if let Some(chat) = &ledger_chat {
            let hidden = context_plan::hidden_messages(request.messages.len(), &origin, &plan);
            if !hidden.is_empty() {
                let cap = plan.as_ref().map_or(0, |p| p.available * policy.evidence_cap_pct as usize / 100);
                if let Some(evidence) = super::recall::auto_recall(chat, &initial_user_query, &hidden, cap, history_mode == context_plan::HistoryMode::None) {
                    if let Some(last) = augmented_messages.last_mut() {
                        context_plan::prepend_text(&mut last.content, &evidence.block);
                    }
                    turn_block = if hint.is_empty() { evidence.block } else { format!("{}

{}", evidence.block, hint) };
                    plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
                    recall_report = evidence.report;
                } else {
                    recall_report = json!({ "hidden_messages": hidden.len(), "recalled": [] });
                }
            }
        }
        let recall_ms = recall_started.elapsed().as_millis() as u64;
        // The open task's checkpoint, when the prompt does not show the whole chat (or was
        // just compacted): the model keeps its place
        let mut task_report = serde_json::Value::Null;
        if let Some(task) = &open_task {
            let hidden = context_plan::hidden_messages(request.messages.len(), &origin, &plan);
            if !hidden.is_empty() || compaction.is_some() {
                let block = super::recall::task_block(task);
                if let Some(last) = augmented_messages.last_mut() {
                    context_plan::prepend_text(&mut last.content, &block);
                }
                turn_block = if turn_block.is_empty() { block } else { format!("{block}\n\n{turn_block}") };
                plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
                task_report = json!({ "id": task.id, "stage": task.stage, "source": task.source, "shown": true });
            } else {
                task_report = json!({ "id": task.id, "stage": task.stage, "source": task.source, "shown": false });
            }
        }
        // Notes that travel with this message: pinned after the chat started, or fitting it
        if !block_notes.is_empty() {
            let block = super::recall::notes_block(&block_notes);
            if let Some(last) = augmented_messages.last_mut() {
                context_plan::prepend_text(&mut last.content, &block);
            }
            turn_block = if turn_block.is_empty() { block } else { format!("{block}\n\n{turn_block}") };
            plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
        }
        // The project's items that fit this message (`<context>`);
        // each item goes once in a chat
        let mut project_sent = Vec::new();
        if let Some(p) = &project {
            let earlier = if compaction.is_some() { Vec::new() } else { ledger.as_ref().map(|l| l.project_sent.clone()).unwrap_or_default() };
            let known = p.known(&earlier);
            let items = p.workspace.matched(&initial_user_query, previous_user_query.as_deref(), &known);
            if let Some((block, keys)) = p.workspace.context_block(&items, cluaiz_agents::workspace::budget_for(n_ctx_limit) / 2, project_read) {
                project_sent.extend(keys);
                if let Some(last) = augmented_messages.last_mut() {
                    context_plan::prepend_text(&mut last.content, &block);
                }
                turn_block = if turn_block.is_empty() { block } else { format!("{block}\n\n{turn_block}") };
                plan = context_plan::plan_messages(&state.host, &augmented_messages, n_ctx_limit, answer_reserve, thinks, &policy);
            }
        }
        let mut plan_report = context_plan::report(&plan, history_mode, &policy, compaction.as_ref());
        plan_report["recall"] = recall_report;
        plan_report["notes"] = json!({
            "system": z0_notes.iter().map(|n| n.id.clone()).collect::<Vec<_>>(),
            "with_message": block_notes.iter().map(|n| n.id.clone()).collect::<Vec<_>>(),
        });
        plan_report["task"] = task_report;
        plan_report["project"] = super::project::report(project.as_ref());
        if !plan_report["project"].is_null() {
            plan_report["project"]["with_message"] = json!(project_sent);
            plan_report["project"]["read_item"] = json!(project_read);
            plan_report["project"]["http_request"] = json!(api_call);
        }

        // 🧠 1. THINKING MONOLOGUE VISIBILITY (think_mode: "on" | "off" | "auto")
        let active_think_mode = request
            .think_mode
            .as_ref()
            .map(|v| {
                if let Some(s) = v.as_str() {
                    match s.to_lowercase().as_str() {
                        "off" | "false" | "0" | "hide" => "off".to_string(),
                        "on" | "true" | "1" | "show" => "on".to_string(),
                        _ => "auto".to_string(),
                    }
                } else if let Some(b) = v.as_bool() {
                    if b {
                        "on".to_string()
                    } else {
                        "off".to_string()
                    }
                } else if let Some(n) = v.as_i64() {
                    if n == 0 {
                        "off".to_string()
                    } else {
                        "on".to_string()
                    }
                } else {
                    "auto".to_string()
                }
            })
            .unwrap_or_else(|| settings.optimization.think_mode.name().to_string()); // no think_mode: the user's default

        // 🧠 2. Thinking budget ("Effort"): the request's value, else the user's default setting
        let active_reasoning_effort = request
            .reasoning_effort
            .unwrap_or(settings.optimization.reasoning_effort);
        let reasoning_budget_message = request
            .reasoning_budget_message
            .clone()
            .or_else(|| settings.optimization.reasoning_budget_message.clone());

        let mut chat_messages = Vec::with_capacity(augmented_messages.len());
        for m in &augmented_messages {
            chat_messages.push(cluaiz_core::ChatMessage::new(
                m.role.clone(),
                m.content.text_content(),
            ));
        }

        // 🎯 Answer limit, text and media alike: the request's max_tokens, else until the model ends
        // or the context does (llama.cpp's n_predict -1). Fitting the history into the context
        // (context shifting) happens in the engine with the model's own token counts.
        let validated_max_tokens = Some(validated_max_tokens.unwrap_or(n_ctx_limit));

        let mut system_prompt_chars = 0;
        let mut history_chars = 0;
        let mut user_prompt_chars = 0;
        let total_msgs = chat_messages.len();
        for (i, msg) in chat_messages.iter().enumerate() {
            let c_len = msg.content.len();
            if msg.role == "system" {
                system_prompt_chars += c_len;
            } else if i == total_msgs.saturating_sub(1) {
                user_prompt_chars = c_len;
            } else {
                history_chars += c_len;
            }
        }

        // Only what the request sent; missing values stay null so the engine's fallback order applies
        let samplers = cluaiz_core::SamplerDefaults {
            temp: request.temperature,
            top_p: request.top_p,
            top_k: request.top_k,
            min_p: request.min_p,
            presence_penalty: request.presence_penalty,
            frequency_penalty: request.frequency_penalty,
            repeat_penalty: request.repetition_penalty,
            seed: request.seed.and_then(|s| u32::try_from(s).ok()),
        };

        let envelope = cluaiz_core::ChatEnvelope {
            messages: chat_messages,
            samplers: samplers.clone(),
            think_mode: active_think_mode.clone(),
            reasoning_effort: active_reasoning_effort,
            reasoning_budget_message: reasoning_budget_message.clone(),
            chat_template_kwargs: request.chat_template_kwargs.clone(),
            grammar: request.grammar.clone(),
            response_format: request.response_format.clone(),
            // In the struct, not patched into the JSON afterwards: an image request is built from
            // this struct (`prepared_media` below) and needs the same function schemas
            tools: (!template_tools.is_empty()).then(|| json!(template_tools)),
            tool_choice: (tool_choice.mode != "auto" && !template_tools.is_empty()).then(|| tool_choice.mode.to_string()),
            parallel_tool_calls: request.parallel_tool_calls == Some(true) && !template_tools.is_empty(),
            stop: request.stop.clone().map(|s| s.into_vec()).unwrap_or_default(),
            logit_bias: logit_bias.clone(),
        };
        let cancel_signal = request.turn_cancel.clone()
            .or_else(|| progress.as_ref().map(|p| p.cancellation()))
            .unwrap_or_else(|| Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let prepared_media = if let Some(lease) = media_lease.clone() {
            if let Some(p) = &progress {
                p.set_message_offset(
                    augmented_messages
                        .len()
                        .saturating_sub(request.messages.len()),
                );
            }
            let typed = envelope
                .clone()
                .try_map_messages(|_| async {
                    augmented_messages
                        .iter()
                        .map(|message| {
                            Ok(cluaiz_core::ChatMessage {
                                role: message.role.clone(),
                                content: message.content.input_parts()?,
                            })
                        })
                        .collect::<anyhow::Result<Vec<_>>>()
                })
                .await
                .map_err(|error| {
                    error_response(
                        request,
                        request_id,
                        error.to_string(),
                        "invalid_request_error",
                        Some("invalid_media"),
                    )
                })?;
            let (owned_state, owned_settings) = (state.clone(), settings.clone());
            let owner = request.caller_user.as_deref().is_none_or(|user| user == cluaiz_agents::memory::directory::LOCAL_USER);
            let (cancellation, observer) = (cancel_signal.clone(), progress.clone());
            // A disconnected preflight must not release the permit while spawn_blocking decodes.
            let (prepared, _) = lease
                .prepare(cancel_signal.clone(), async move {
                    prepare_authorized_media(
                        &owned_state,
                        owner,
                        typed,
                        &owned_settings,
                        document_images,
                        Some(cancellation),
                        observer,
                    )
                    .await
                })
                .await
                .map_err(|error| {
                    error_response(
                        request,
                        request_id,
                        format!("Media preparation task failed: {error}"),
                        "engine_error",
                        None,
                    )
                })?;
            Some(prepared.map_err(|(kind, error)| {
                error_response(
                    request,
                    request_id,
                    error,
                    kind,
                    Some("media_preparation_failed"),
                )
            })?)
        } else {
            None
        };
        let mut json_prompt = envelope.to_prompt();
        if request.return_prompt == Some(true) {
            if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&json_prompt) {
                value["return_prompt"] = json!(true);
                json_prompt = value.to_string();
            }
        }
        // The KV matching mode travels with the envelope; unknown values are ignored
        if let Some(mode) = request.kv_reuse.as_deref() {
            if matches!(mode, "prefix" | "chunk") {
                if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&json_prompt) {
                    value["kv_reuse"] = json!(mode);
                    json_prompt = value.to_string();
                }
            } else {
                tracing::warn!("⚠️ [ChatHandler] Unknown kv_reuse '{}' ignored (prefix or chunk)", mode);
            }
        }

        json_prompt = request.turn.mark(json_prompt);

        // Where the time before the first token goes (model load is reported on its own); also in
        // the context report, for the PERF suite
        let timing = json!({
            "preflight_ms": preflight_started.elapsed().as_millis() as u64,
            "model_load_ms": model_load_ms as u64,
            "registry_template_ms": (registry_ms + before_tools.duration_since(after_load).as_millis()) as u64,
            "tools_ms": after_tools.duration_since(before_tools).as_millis() as u64,
            "plan_ms": after_tools.elapsed().as_millis() as u64,
            // Parts of the above: the history rendered from the ledger, the event log, the first
            // token count of the prompt, recall
            "render_ms": render_ms,
            "ingest_ms": ingest_ms,
            "count_ms": count_ms,
            "recall_ms": recall_ms,
            "matcher_ms": (matcher_ms * 100.0).round() / 100.0,
        });
        tracing::info!(
            "⏱️ [Preflight] {} ms total | model load {} ms | registry + template + tags {} ms | skills + tools {} ms | rest {} ms",
            preflight_started.elapsed().as_millis(),
            model_load_ms,
            registry_ms + before_tools.duration_since(after_load).as_millis(),
            after_tools.duration_since(before_tools).as_millis(),
            after_tools.elapsed().as_millis(),
        );

        Ok(Self {
            admission: None,
            request_id: request_id.to_string(),
            // A temporary (private) chat keeps nothing on disk, so it gets no saved KV
            chat_id: request
                .session_id
                .clone()
                .filter(|_| request.temporary_chat.is_none()),
            target_slot: target_slot.to_string(),
            resolved_model_name,
            active_model_path,
            dynamic_context_limit,
            n_ctx_limit,
            chat_tmpl,
            tool_role,
            native_tools: !template_tools.is_empty(),
            start_prompt: match &auto_loaded {
                Some(step) => super::tool_turns::with_steps(&json_prompt, std::slice::from_ref(step), tool_role),
                None => json_prompt.clone(),
            },
            auto_loaded,
            dyn_think_start,
            dyn_think_end,
            active_think_mode,
            active_reasoning_effort,
            reasoning_budget_message,
            validated_max_tokens,
            local_context: Default::default(),
            skip_brain,
            samplers,
            logit_bias,
            approval_mode,
            system_prompt_chars,
            history_chars,
            user_prompt_chars,
            // Tools in the system prompt; tools loaded in the conversation can still be found
            // again (the turn holding them may have been dropped for room)
            loaded_tool_ids: tool_ids_to_compile.clone(),
            ledger_turn: ledger_chat.clone().zip(current_turn_key.clone()),
            live_turn: if request.preview { None } else { live_conversation.zip(current_turn_key) },
            message_count: request.messages.len(),
            memory_tools: memory_tools || remember_tool,
            z0_note_ids,
            policy: policy.clone(),
            user: note_user.clone(),
            asked_by,
            project: project.as_ref().map(|p| p.workspace.clone()),
            project_read,
            api_call,
            project_sent,
            _foreground: foreground,
            tool_hint: turn_block,
            tools_report,
            timing,
            plan_report,
            active_tool_ids: tool_ids_to_compile,
            tool_load_room,
            client_tools,
            extension_tools,
            agent_tool,
            json_prompt,
            prepared_media,
            media_lease,
            provider,
            request_settings: settings,
            cancel_signal,
            progress,
            skip_reasoning: Arc::new(std::sync::atomic::AtomicBool::new(
                request.skip_reasoning == Some(true),
            )),
            initial_user_query,
            send_telemetry,
            include_usage,
            start_time,
            model_load_ms,
        })
    }

    /// Both streaming modes and tool continuations use this typed dispatch boundary.
    pub async fn dispatch(
        &self,
        host: &cluaiz_runtime::EngineHost,
        pivot: Option<&str>,
        max_tokens: usize,
    ) -> cluaiz_runtime::HostResponse {
        if let Some(run) = &self.provider {
            if let Some(prepared) = &self.prepared_media {
                // A provider takes its tools from the start prompt: the final answer gets none
                // and other steps also get the functions of tools loaded in this answer (`ToolTurns::media_pivot`)
                let start = if is_final_answer_pivot(pivot) {
                    without_tools(&self.start_prompt)
                } else {
                    with_loaded_functions(&self.start_prompt, pivot)
                };
                return match media_continuation(prepared, pivot) {
                    Ok(prepared) => run.dispatch_prepared(prepared, &start, max_tokens, &self.active_think_mode, self.active_reasoning_effort, Arc::clone(&self.cancel_signal)).await,
                    Err(error) => cluaiz_runtime::HostResponse::Error(error.to_string()),
                };
            }
            return run.dispatch(pivot.unwrap_or(&self.start_prompt), max_tokens, &self.active_think_mode, self.active_reasoning_effort, Arc::clone(&self.cancel_signal)).await;
        }
        if let Some(prepared) = &self.prepared_media {
            let prepared = match media_continuation(prepared, pivot) {
                Ok(prepared) => prepared,
                Err(error) => return cluaiz_runtime::HostResponse::Error(error.to_string()),
            };
            let Some(path) = &self.active_model_path else {
                return cluaiz_runtime::HostResponse::Error(
                    "Selected media model identity is missing".into(),
                );
            };
            host.dispatch_prepared_with_progress(
                prepared,
                max_tokens,
                path,
                &self.request_settings,
                Some(Arc::clone(&self.cancel_signal)),
                Some(Arc::clone(&self.skip_reasoning)),
                self.progress.clone(),
                self.media_lease.clone(),
                self.chat_id.as_deref(),
                Some(Arc::clone(&self.local_context)),
            )
            .await
        } else {
            let Some(path) = &self.active_model_path else {
                return cluaiz_runtime::HostResponse::Error(
                    "Selected model identity is missing".into(),
                );
            };
            host.dispatch_chat_text(
                pivot.unwrap_or(&self.start_prompt),
                max_tokens,
                path,
                &self.request_settings,
                Arc::clone(&self.cancel_signal),
                Arc::clone(&self.skip_reasoning),
                self.chat_id.as_deref(),
                // Saved once when the turn ends (`TurnMemory`), not after every tool step
                false,
                Some(Arc::clone(&self.local_context)),
            )
            .await
        }
    }
}

#[cfg(test)]
mod usage_option_tests {
    use super::wants_usage;
    use serde_json::json;

    #[test]
    fn only_include_usage_true_asks_for_the_usage_chunk() {
        assert!(wants_usage(Some(&json!({ "include_usage": true }))));
        assert!(!wants_usage(Some(&json!({ "include_usage": false }))));
        assert!(!wants_usage(Some(&json!({ "include_usage": "true" }))));
        assert!(!wants_usage(Some(&json!({}))));
        assert!(!wants_usage(None));
    }
}

#[cfg(test)]
mod media_tool_step_tests {
    use super::{media_continuation, with_loaded_functions};
    use cluaiz_core::{media::PreparedPart, ChatEnvelope, ChatMessage};
    use serde_json::{json, Value};

    fn function(name: &str) -> Value {
        json!({ "type": "function", "function": { "name": name, "parameters": { "type": "object" } } })
    }

    fn names(tools: Option<&Value>) -> Vec<String> {
        tools
            .and_then(Value::as_array)
            .map(|tools| tools.iter().filter_map(|t| t.pointer("/function/name")?.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    fn image_request() -> ChatEnvelope<Vec<PreparedPart>> {
        ChatEnvelope {
            messages: vec![ChatMessage { role: "user".into(), content: vec![PreparedPart::Text { text: "What is 2+2 and the image colour?".into() }] }],
            samplers: Default::default(),
            think_mode: "off".into(),
            reasoning_effort: Default::default(),
            reasoning_budget_message: None,
            chat_template_kwargs: None,
            grammar: None,
            response_format: None,
            tools: Some(json!([function("load_tool")])),
            tool_choice: Some("required".into()),
            parallel_tool_calls: false,
            stop: Vec::new(),
            logit_bias: Vec::new(),
        }
    }

    /// Run 73: after `load_tool("math")` on an image request the next step did not list the math
    /// functions, so the model called `load_tool` again until the repeat limit
    #[test]
    fn media_step_after_load_tool_lists_the_loaded_functions() {
        let pivot = format!(
            "[PIVOT_CONTINUE]{}",
            json!({ "pivot_prompt": "Loaded tool math.", "tools": [function("math_evaluate"), function("load_tool")] })
        );
        let continued = media_continuation(&image_request(), Some(&pivot)).unwrap();
        assert_eq!(names(continued.tools.as_ref()), ["load_tool", "math_evaluate"]);
        assert_eq!(continued.tool_choice, None);

        // A provider takes its tools from the start prompt: the loaded functions are added there too
        let start = json!({ "messages": [], "tools": [function("load_tool")] }).to_string();
        let start: Value = serde_json::from_str(&with_loaded_functions(&start, Some(&pivot))).unwrap();
        assert_eq!(names(start.get("tools")), ["load_tool", "math_evaluate"]);
    }

    #[test]
    fn media_step_without_loaded_tools_keeps_the_request_tools() {
        let pivot = format!("[PIVOT_CONTINUE]{}", json!({ "pivot_prompt": "Result: 4." }));
        let continued = media_continuation(&image_request(), Some(&pivot)).unwrap();
        assert_eq!(names(continued.tools.as_ref()), ["load_tool"]);
        let start = json!({ "messages": [], "tools": [function("load_tool")] }).to_string();
        assert_eq!(with_loaded_functions(&start, Some(&pivot)), start);
    }

    #[test]
    fn media_final_answer_offers_no_tools_even_with_loaded_ones() {
        let pivot = format!(
            "[PIVOT_CONTINUE]{}",
            json!({ "pivot_prompt": "Answer now.", "final_answer": true, "tools": [function("math_evaluate")] })
        );
        let continued = media_continuation(&image_request(), Some(&pivot)).unwrap();
        assert!(continued.tools.is_none());
    }
}
