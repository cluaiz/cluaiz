use super::context_plan;
use super::types::{ExternalChatRequest, TemporaryChatMode};
use crate::state::AppState;
use crate::utils::prepare_authorized_media;
use axum::response::IntoResponse;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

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
    /// The workspace's agent files, for `read_item` (None: the chat got none of them)
    pub project: Option<Arc<cluaiz_agents::workspace::Workspace>>,
    /// `read_item` was offered
    pub project_read: bool,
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
        let preflight_started = std::time::Instant::now();
        // A chat request in flight: idle-time jobs stop and wait
        let foreground = super::background::Foreground::begin();
        super::background::ensure_started(state);
        let schema = cluaiz_security::PermissionSchema::load();
        let send_telemetry = schema.stream_telemetry;
        let include_usage = wants_usage(request.stream_options.as_ref());

        // The selected chat model owns its multimodal inputs; an image does not substitute a slot model.
        let target_slot = "chat_slot";
        let has_media = request
            .messages
            .iter()
            .any(|message| message.content.has_media());
        crate::utils::slots::log_capability_guidance(
            &schema,
            target_slot,
            &[
                "chat-completion",
                "text-generation",
                "vision-chat",
                "multimodal-vision",
            ],
        );

        // A provider's model: nothing is loaded here; the Engine prepares the chat as for an
        // installed model and the provider generates it
        let provider = crate::providers::target_for_model(request.model.as_deref()).map(|target| {
            let mut extra = serde_json::Map::new();
            if let Some(stop) = request.stop.clone().map(|s| s.into_vec()).filter(|s| !s.is_empty()) {
                extra.insert("stop".into(), json!(stop));
            }
            if let Some(bias) = request.logit_bias.as_ref().filter(|b| !b.is_empty()) {
                extra.insert("logit_bias".into(), json!(bias));
            }
            if let Some(user) = request.user.as_ref() {
                extra.insert("user".into(), json!(user));
            }
            if let Some(choice) = request.tool_choice.as_ref().filter(|v| !v.is_null()) {
                extra.insert("tool_choice".into(), choice.clone());
            }
            if let Some(n) = request.n {
                extra.insert("n".into(), json!(n));
            }
            if let Some(logprobs) = request.logprobs {
                extra.insert("logprobs".into(), json!(logprobs));
            }
            if let Some(top_logprobs) = request.top_logprobs {
                extra.insert("top_logprobs".into(), json!(top_logprobs));
            }
            Arc::new(crate::providers::ProviderRun::new(target, request.answer_limit(), extra))
        });
        if let Some(run) = &provider {
            if let Err(message) = run.target.check_kind("chat") {
                return Err(error_response(request, request_id, message, "invalid_request_error", Some("model_kind")));
            }
        }
        // An installed model: fields it cannot honour are refused, not silently ignored
        if provider.is_none() {
            if let Some((field, message)) = request.unsupported_on_installed_model() {
                return Err(error_response_with_param(request, request_id, message, "invalid_request_error", Some("unsupported_parameter"), Some(field)));
            }
        }
        // OpenAI `logit_bias` for an installed model (a provider gets the request's own map)
        let logit_bias = if provider.is_none() {
            request.logit_bias_pairs().map_err(|message| {
                error_response_with_param(request, request_id, message, "invalid_request_error", Some("invalid_value"), Some("logit_bias"))
            })?
        } else {
            Vec::new()
        };
        // The approval mode of this request only; the global setting is read, never written
        let approval_mode = request.approval_mode_id(&cluaiz_security::PermissionSchema::load().agent_security_mode).map_err(|message| {
            error_response_with_param(request, request_id, message, "invalid_request_error", Some("invalid_value"), Some("approval_mode"))
        })?;
        let mut active_model_path = if provider.is_some() { None } else { crate::utils::slots::resolve_model_path(&schema, target_slot) };
        let mut resolved_model_name = "default-system-model".to_string();

        if let Some(run) = &provider {
            resolved_model_name = run.target.full_name();
            tracing::info!("🤖 [API] {} answers at the provider {}", resolved_model_name, run.target.provider);
        } else if let Some(ref m_id) = request.model {
            if !m_id.trim().is_empty() {
                if let Some(explicit_path) = crate::utils::slots::resolve_model_by_id(m_id) {
                    tracing::info!(
                        "🤖 [API] Model override requested. Resolved '{}' to {:?}",
                        m_id,
                        explicit_path
                    );
                    active_model_path = Some(explicit_path);
                    resolved_model_name = m_id.clone();
                } else {
                    return Err(error_response(
                        request,
                        request_id,
                        format!("Requested model '{}' was not found", m_id),
                        "invalid_request_error",
                        Some("model_not_found"),
                    ));
                }
            }
        } else {
            tracing::info!(
                "🤖 [API] No model specified (null). Falling back to default '{}' model.",
                target_slot
            );
        }

        // After the model check: a wrong name is the caller's error (400), even while busy
        // Waits behind a running attachment request, in arrival order, before decoding; refused only
        // after QUEUE_WAIT
        let media_lease = if has_media {
            Some(state.host.media_admission.acquire(cluaiz_runtime::media_admission::QUEUE_WAIT).await.ok_or_else(|| {
                error_response(request, request_id,
                    "Earlier chat attachment requests kept the media pipeline busy for 120 seconds; retry later".into(),
                    "resource_error", Some("media_busy"))
            })?)
        } else {
            None
        };

        // Ensure we actually have a path to load (Auto-heal fallback)
        if active_model_path.is_none() && !has_media && provider.is_none() {
            let installed = cluaiz_models::registry::InstalledStateRegistry::load();
            for (id, entry) in &installed.installed_models {
                if entry.category == "chat" {
                    if let Some(p) = crate::utils::slots::resolve_model_by_id(id) {
                        tracing::info!("🔄 [API] Missing slot model auto-healed fallback to installed '{}' ({:?})", id, p);
                        active_model_path = Some(p);
                        resolved_model_name = id.clone();
                        break;
                    }
                }
            }
        }

        if active_model_path.is_none() && provider.is_none() {
            let err_msg = format!(
                "No model is currently loaded in slot '{}' and no valid override was provided.",
                target_slot
            );
            return Err(error_response(
                request,
                request_id,
                err_msg,
                "invalid_request_error",
                Some("model_not_found"),
            ));
        }

        let mut settings = cluaiz_core::Settings::current();
        if let Some(params) = &request.llama {
            if let Err(e) = params.apply_to(&mut settings.optimization) {
                return Err(error_response(
                    request,
                    request_id,
                    format!("Invalid \"llama\" params: {}", e),
                    "invalid_request_error",
                    Some("invalid_llama_params"),
                ));
            }
        }

        // Load (or reuse) the model now, so every token budget below uses the context llama.cpp really created
        let is_gguf = active_model_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("gguf"))
            .unwrap_or(false);
        // A bias needs the model's token ids: llama.cpp's vocabulary is `tokenizer.ggml.tokens`
        if !logit_bias.is_empty() {
            if let Some(path) = &active_model_path {
                let checked = if is_gguf {
                    match cluaiz_models::GgufProber::read_header(path).ok().and_then(|header| header.token_count()) {
                        Some(vocabulary) => super::types::check_vocabulary(&logit_bias, vocabulary),
                        // Unreadable here: the sampler still drops ids past the vocabulary
                        None => Ok(()),
                    }
                } else {
                    Err("logit_bias works on GGUF models only (send an empty object or leave it out)".to_string())
                };
                if let Err(message) = checked {
                    return Err(error_response_with_param(request, request_id, message, "invalid_request_error", Some("invalid_value"), Some("logit_bias")));
                }
            }
        }
        // A provider's model reads what the provider supports (it says when it does not); files
        // arrive as their text
        let document_images = if has_media && provider.is_none() {
            let capability_check =
                (|| -> anyhow::Result<bool> {
                    if !is_gguf {
                        anyhow::bail!("Typed ONNX chat media dispatch is not implemented yet");
                    }
                    let model = active_model_path
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("No selected model"))?;
                    let package = cluaiz_models::capabilities::PackageCapabilities::inspect(model)?;
                    let supported = package.supported_inputs();
                    let mut requires_projector = false;
                    for message in &request.messages {
                        for part in message.content.input_parts()? {
                            let input = match part {
                                cluaiz_core::media::InputPart::Image { .. }
                                | cluaiz_core::media::InputPart::Video { .. } => {
                                    cluaiz_core::Modality::Image
                                }
                                cluaiz_core::media::InputPart::Audio { .. } => {
                                    cluaiz_core::Modality::Audio
                                }
                                _ => cluaiz_core::Modality::Text,
                            };
                            requires_projector |= input != cluaiz_core::Modality::Text;
                            if matches!(
                                part,
                                cluaiz_core::media::InputPart::Video {
                                    include_audio: true,
                                    ..
                                }
                            ) && !supported.contains(&cluaiz_core::Modality::Audio)
                            {
                                anyhow::bail!(
                                    "Video soundtrack requires selected model audio input support"
                                );
                            }
                            if !supported.contains(&input) {
                                anyhow::bail!(
                                    "Selected model does not declare {:?} input support",
                                    input
                                );
                            }
                        }
                    }
                    if requires_projector && package.projector.is_none() {
                        anyhow::bail!("Media projector is missing or ambiguous");
                    }
                    Ok(supported.contains(&cluaiz_core::Modality::Image)
                        && package.projector.is_some())
                })();
            match capability_check {
                Ok(document_images) => document_images,
                Err(error) => {
                    return Err(error_response(
                        request,
                        request_id,
                        error.to_string(),
                        "invalid_request_error",
                        Some("unsupported_media"),
                    ))
                }
            }
        } else {
            false
        };
        let load_started = std::time::Instant::now();
        if let Some(p) = &progress {
            p.emit(
                cluaiz_core::processing::ProcessingStage::ModelLoading,
                cluaiz_core::processing::ProcessingState::Running,
                None,
                None,
            );
        }
        if let (Some(model_path), true) = (active_model_path.as_ref(), is_gguf) {
            if let Err(e) = state
                .host
                .ensure_loaded(&resolved_model_name, model_path, &settings)
                .await
            {
                let err_msg = format!("Model could not be loaded: {}", e);
                tracing::error!("❌ [API] {}", err_msg);
                // Not enough free memory is the machine's state, not an engine failure (503, not 500)
                let code = e
                    .downcast_ref::<cluaiz_runtime::PlacementRefused>()
                    .map(|_| "insufficient_memory");
                return Err(error_response(
                    request,
                    request_id,
                    err_msg,
                    "engine_load_error",
                    code,
                ));
            }
        }
        let model_load_ms = load_started.elapsed().as_millis();
        if let Some(p) = &progress {
            p.emit(
                cluaiz_core::processing::ProcessingStage::ModelLoading,
                cluaiz_core::processing::ProcessingState::Completed,
                None,
                None,
            );
        }
        let start_time = std::time::Instant::now();

        let after_load = std::time::Instant::now();
        let installed_registry = cluaiz_models::registry::InstalledStateRegistry::load();
        let active_model_entry = installed_registry
            .installed_models
            .get(&resolved_model_name)
            .or_else(|| {
                schema
                    .active_slots
                    .get(target_slot)
                    .and_then(|slot| slot.model_id.as_deref())
                    .and_then(|id| installed_registry.installed_models.get(id))
            })
            .or_else(|| {
                let clean = resolved_model_name.trim_end_matches(".gguf");
                installed_registry.installed_models.get(clean)
            });

        // GGUF: context llama.cpp created at load. Other formats: the registry's context window.
        let dynamic_context_limit = match (is_gguf, cluaiz_core::active_context_tokens()) {
            _ if provider.is_some() => provider.as_ref().map(|run| run.target.context() as usize).unwrap_or(2048),
            (true, Some(n)) => n as usize,
            (true, None) => {
                return Err(axum::response::Json(json!({
                    "error": { "message": "No model context is active after load", "type": "engine_load_error" }
                })).into_response());
            }
            // Unchanged ONNX behaviour (registry value, 2048 floor) — not part of the GGUF planner
            (false, _) => active_model_entry
                .map(|m| {
                    cluaiz_models::StructuralDNA::parse_context_string(&m.metadata.context_window)
                })
                .unwrap_or(2048)
                .max(2048),
        };

        // 🧬 Resolve Model Chat Template
        let chat_tmpl = active_model_entry
            .and_then(|entry| entry.metadata.chat_template.clone())
            .or_else(|| {
                active_model_path.as_ref().and_then(|path: &PathBuf| {
                    if path.extension().and_then(|e: &std::ffi::OsStr| e.to_str()) == Some("gguf") {
                        cluaiz_models::GgufProber::probe_file(path)
                            .ok()
                            .and_then(|probe| probe.chat_template)
                    } else {
                        None
                    }
                })
            });

        // 🧬 Resolve Dynamic Model Thinking Markers Directly from llama.cpp Native Engine (Zero Hardcoding)
        let (dyn_think_start, dyn_think_end): (Option<String>, Option<String>) =
            if provider.is_some() {
                (Some(crate::providers::THINK_START.to_string()), Some(crate::providers::THINK_END.to_string()))
            } else {
                let native_tags = state.host.get_thinking_tags(chat_tmpl.as_deref()).await;
                if native_tags.0.is_some() || native_tags.1.is_some() {
                    native_tags
                } else if let Some(entry) = active_model_entry {
                    let st = entry.metadata.think_start_tag.clone().filter(|s| {
                        !s.is_empty() && !s.contains("tool") && !s.contains("important")
                    });
                    let et = entry.metadata.think_end_tag.clone().filter(|s| {
                        !s.is_empty() && !s.contains("tool") && !s.contains("important")
                    });
                    (st, et)
                } else {
                    (None, None)
                }
            };

        let validated_max_tokens = request.answer_limit().map(|t| t.min(dynamic_context_limit));
        let skip_brain = matches!(request.temporary_chat, Some(TemporaryChatMode::Strict));

        // The chat's ledger: what the Engine added to its earlier turns (tool hints and tool
        // steps), which the client does not send back. Private chats keep none.
        let ledger_chat = request.session_id.clone().filter(|_| request.temporary_chat.is_none());
        // Without a session id the conversation's ledger lives in memory only, so its next turn
        // renders this one the same way and reuses the KV cache (`live_ledger`)
        let live_conversation = (request.session_id.is_none() && request.temporary_chat.is_none())
            .then(|| super::live_ledger::conversation(&request.messages));
        let ledger = match (&ledger_chat, live_conversation) {
            (Some(chat), _) => Some(cluaiz_agents::ChatLedger::get(chat)),
            (None, Some(conversation)) => super::live_ledger::get(conversation),
            (None, None) => None,
        };
        if let (Some(chat), Some(saved)) = (&ledger_chat, &ledger) {
            // After a restart the chat's loaded tools come back from disk
            cluaiz_agents::SessionToolManager::restore_if_missing(chat, saved.bindings.clone());
        }

        // 🚀 RESOLVE ACTIVE SESSION TOOLS & COMPILE MARKET-STANDARD PROMPT SCHEMAS
        // Tools bound by the client go into the system prompt; tools the model loaded with
        // load_tool stay in the conversation where they were loaded.
        let mut tool_ids_to_compile: Vec<String> = Vec::new();
        let mut inline_tool_ids: Vec<String> = Vec::new();

        if let Some(ref sid) = request.session_id {
            let session_tools = cluaiz_agents::SessionToolManager::get_session_tools(sid);
            for tool_binding in session_tools {
                if tool_binding.inline {
                    inline_tool_ids.push(tool_binding.id);
                } else if !tool_ids_to_compile.contains(&tool_binding.id) {
                    tool_ids_to_compile.push(tool_binding.id);
                }
            }
        }

        // Earlier turns as the model saw them: each user message gets back the block the Engine
        // put in front of it, followed by that turn's tool steps
        let history_mode = context_plan::HistoryMode::parse(request.history_mode.as_deref());
        let policy = context_plan::policy(request.context_policy.as_ref());
        // Native tool calls: the template renders tool turns itself, so results are tool messages
        // A provider's model: OpenAI function calling, results as `tool` messages
        let native_tools = policy.tool_format == "native" && (provider.is_some() || super::tool_turns::template_renders_tools(chat_tmpl.as_deref()));
        let tool_role = native_tools || provider.is_some() || super::tool_turns::template_has_tool_role(chat_tmpl.as_deref());
        let render_started = std::time::Instant::now();
        let rendered = context_plan::render_history(&request.messages, ledger.as_ref(), tool_role, history_mode, policy.recent_turns_min);
        let render_ms = render_started.elapsed().as_millis() as u64;
        let mut augmented_messages = rendered.messages;
        let mut origin = rendered.origin;
        // Durable notes: pinned ones go into the system prompt, chosen when the chat starts (and
        // kept in its ledger, so the system prompt stays the same); later ones travel with the
        // message, like the ones that fit it
        let workspace = super::recall::current_workspace();
        let note_query = request.messages.last().map(|m| m.content.text_content()).unwrap_or_default();
        let note_user = super::recall::note_user(request.user.as_deref());
        // A plain prompt (Ollama's /api/generate and /api/chat) gets none of what the Engine adds:
        // no notes, no agent files, no Engine tools; only the client's own tools (`plain_prompt`)
        let (pinned_notes, relevant_notes) = if request.plain_prompt {
            (Vec::new(), Vec::new())
        } else {
            super::recall::notes_for(state, &policy, note_user.as_deref(), ledger_chat.as_deref(), &workspace, &note_query).await.map_err(|error| error_response(request, request_id, format!("The notes store could not be read: {error}"), "server_error", Some("notes_unavailable")))?
        };
        let starting = ledger.as_ref().is_none_or(|saved| saved.turns.is_empty() && saved.notes.is_none())
            && request.messages.iter().filter(|m| !m.role.eq_ignore_ascii_case("system")).count() <= 1;
        let z0_note_ids: Vec<String> = match ledger.as_ref().and_then(|saved| saved.notes.clone()) {
            Some(ids) if !starting => ids,
            _ => pinned_notes.iter().map(|n| n.id.clone()).collect(),
        };
        let z0_notes: Vec<_> = pinned_notes.iter().filter(|n| z0_note_ids.contains(&n.id)).cloned().collect();
        let mut block_notes: Vec<_> = pinned_notes.iter().filter(|n| !z0_note_ids.contains(&n.id)).cloned().collect();
        block_notes.extend(relevant_notes);
        // The workspace's agent files (AGENTS.md, .agents/), as the terminal agent reads them: the
        // same files give the same text, so the system prompt stays the same while they do
        let project = if request.plain_prompt { None } else { super::project::for_chat(&policy, dynamic_context_limit, skip_brain)
            .map_err(|error| error_response(request, request_id, error, "server_error", Some("project_memory_unavailable")))? };
        let project_text = project.as_ref().map(|p| p.prompt.text.clone()).unwrap_or_default();
        context_plan::inject(&mut augmented_messages, &mut origin, "", &project_text);
        context_plan::inject(&mut augmented_messages, &mut origin, "", &super::recall::notes_system(&z0_notes));
        // The chat's event log: what the client sent (a preview changes nothing)
        let ingest_started = std::time::Instant::now();
        if let (Some(chat), false) = (&ledger_chat, request.preview) {
            super::ingest_events::ingest_request(chat, &request.messages, &resolved_model_name);
        }
        let ingest_ms = ingest_started.elapsed().as_millis() as u64;
        let current_turn_key = rendered.current_key;

        if let Some(ref tools_vec) = request.tools {
            for tool_val in tools_vec {
                let tid_opt = tool_val
                    .as_str()
                    .or_else(|| tool_val.get("id").and_then(|v| v.as_str()))
                    .or_else(|| tool_val.get("name").and_then(|v| v.as_str()));
                if let Some(tool_id) = tid_opt {
                    let tid = tool_id.to_string();
                    if !tool_ids_to_compile.contains(&tid) {
                        tool_ids_to_compile.push(tid.clone());
                    }
                    if let Some(turns_val) = tool_val.get("turns").and_then(|v| v.as_i64()) {
                        if let Some(ref sid) = request.session_id {
                            let binding = cluaiz_agents::SessionToolBinding {
                                id: tid,
                                turns: turns_val as i32,
                                inline: false,
                                pinned: false,
                                idle: 0,
                            };
                            cluaiz_agents::SessionToolManager::update_session_tools(
                                sid,
                                vec![binding],
                                vec![],
                            );
                        }
                    }
                }
            }
        }

        // OpenAI `tool_choice`, passed to llama.cpp's template layer ("auto", "none", "required")
        let tool_choice = request.tool_choice_mode().map_err(|message| {
            error_response_with_param(request, request_id, message, "invalid_request_error", Some("invalid_value"), Some("tool_choice"))
        })?;
        // OpenAI function definitions: rendered for the model like any tool, run by the client. A
        // named tool_choice keeps only that function
        let client_schemas: Vec<serde_json::Value> = request
            .tools
            .iter()
            .flatten()
            .filter(|tool| {
                tool.get("type").and_then(|t| t.as_str()) == Some("function")
                    && tool.get("function").is_some_and(|f| f.get("name").is_some_and(|n| n.is_string()))
            })
            .filter(|tool| tool_choice.function.as_deref().is_none_or(|name| tool["function"]["name"].as_str() == Some(name)))
            .cloned()
            .collect();
        if let (Some(name), true) = (&tool_choice.function, client_schemas.is_empty()) {
            return Err(error_response_with_param(
                request,
                request_id,
                format!("tool_choice names the function '{name}', which is not in tools"),
                "invalid_request_error",
                Some("invalid_value"),
                Some("tool_choice"),
            ));
        }
        // A custom GBNF grammar and tools cannot both shape the answer: llama-server refuses the
        // request (server-common.cpp, "Cannot use custom grammar constraints with tools.")
        let custom_grammar = request.grammar.as_deref().is_some_and(|g| !g.trim().is_empty()) && tool_choice.mode != "none";
        if custom_grammar && !client_schemas.is_empty() {
            return Err(error_response_with_param(
                request,
                request_id,
                "Cannot use custom grammar constraints with tools.".into(),
                "invalid_request_error",
                Some("invalid_value"),
                Some("grammar"),
            ));
        }
        // response_format JSON without the client's tools: the Engine's own functions are left out,
        // as for a custom grammar, so the answer keeps its schema grammar and thinking (e654894f).
        // With them in the prompt the schema could not go to the template: with callable tools it
        // stays out so calls stay possible (`native/stream.rs`, owner decision 2026-11-25)
        let answer_json = request
            .response_format
            .as_ref()
            .and_then(|format| format["type"].as_str())
            .is_some_and(|kind| kind == "json_schema" || kind == "json_object");
        let schema_alone = answer_json && client_schemas.is_empty() && tool_choice.mode != "none";
        let client_tools: Vec<String> = client_schemas
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned))
            .collect();

        let last_message = request
            .messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default();
        let initial_user_query = last_message.text_content();
        // The user's previous message, for short follow-ups ("phir se", "isko chalao")
        let previous_user_query = request
            .messages
            .iter()
            .rev()
            .skip(1)
            .find(|m| m.role.eq_ignore_ascii_case("user"))
            .map(|m| m.content.text_content());
        let before_tools = std::time::Instant::now();

        // tool_choice "none" (OpenAI), a named function, a custom grammar (only the client could
        // have sent tools with it, see above), or a plain prompt: the model gets none of the
        // Engine's tools for this request (the client's own functions, `client_schemas`, are
        // added below)
        if custom_grammar && !request.plain_prompt {
            tracing::info!("📐 [ChatHandler] A custom grammar: the Engine's own functions are left out of this request so the grammar applies");
        }
        if schema_alone && !custom_grammar && !request.plain_prompt {
            tracing::info!("📐 [ChatHandler] response_format without the client's tools: the Engine's own functions are left out of this request so the schema applies");
        }
        let tools_allowed = !request.plain_prompt && tool_choice.mode != "none" && tool_choice.function.is_none() && !custom_grammar && !schema_alone;
        if !tools_allowed {
            tool_ids_to_compile.clear();
        }
        // Tools bound to the chat (loaded earlier, or named in the request) go in whole
        let compiled_tools =
            cluaiz_agents::ToolPromptCompiler::compile_tools(&tool_ids_to_compile).await;

        // Room for tools: what the context has left after the answer's reserve and the
        // conversation, but never less than a quarter of it (the engine drops the oldest turns
        // before it drops tools the model needs)
        let n_ctx_limit = dynamic_context_limit;
        let answer_reserve = cluaiz_core::answer_reserve(request.answer_limit().unwrap_or(n_ctx_limit), n_ctx_limit);
        let thinks = dyn_think_start.as_ref().is_some_and(|tag| !tag.is_empty());
        let reserve_tokens = if thinks { answer_reserve * 2 } else { answer_reserve };
        // Token counts from the loaded model's tokenizer (characters ÷ 3.5 when none is loaded)
        let count_tokens = |texts: &[&str]| context_plan::count(&state.host, texts);
        let conversation_texts: Vec<String> = augmented_messages.iter().map(|m| m.content.text_content()).collect();
        let count_started = std::time::Instant::now();
        let (conversation_counts, counted) =
            count_tokens(&conversation_texts.iter().map(String::as_str).collect::<Vec<_>>());
        let conversation_tokens: usize = conversation_counts.iter().sum();
        if counted {
            tracing::info!(
                "🧮 [Tokens] Conversation {} tokens ({} messages) counted in {:.2} ms",
                conversation_tokens,
                conversation_texts.len(),
                count_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        let tool_tokens = n_ctx_limit
            .saturating_sub(reserve_tokens + conversation_tokens)
            .max(n_ctx_limit / 4)
            .min(n_ctx_limit.saturating_sub(reserve_tokens));
        let max_tool_chars = (tool_tokens as f64 * cluaiz_agents::tool_search::CHARS_PER_TOKEN) as usize;

        // The managed prompts of the inline tool block (`cluaiz_core::prompts`)
        let tools_header = cluaiz_core::tool_calls::tools_header();
        let tools_call_format = cluaiz_core::tool_calls::tools_call_format();
        // Tools run in the open workspace; name it so the model uses paths relative to it.
        let workspace_note = format!(
            "\n{}",
            cluaiz_core::prompts::render("tools.workspace", &[("folder", &cluaiz_agents::ToolsEngine::workspace_dir().display().to_string())])
        );

        // Suggestions (cards and titles) for tools that are installed but not loaded. The model
        // loads one with load_tool when it needs it; nothing goes in whole on its own.
        let discovery = tools_allowed && request.tool_search != Some(false);
        // The prompt leaves earlier messages of the chat out (adaptive / none)
        let history_hidden = history_mode != context_plan::HistoryMode::Recent && request.messages.len() > 1;
        // An open task (work that changed something over several turns, or one the model keeps):
        // looked up only when this chat's tools changed something
        let changed_something = ledger.as_ref().is_some_and(|saved| {
            saved.turns.iter().flat_map(|t| &t.steps).any(|step| {
                let name = step.name.to_lowercase();
                ["write", "edit", "create", "move", "delete", "execute", "run"].iter().any(|w| name.contains(w))
            })
        });
        let open_task = if tools_allowed && (changed_something || history_hidden) {
            ledger_chat.as_deref().and_then(super::recall::open_task)
        } else {
            None
        };
        let mut hint_lines = String::new();
        let mut offer_meta_tools = false;
        let mut suggested = serde_json::Value::Array(Vec::new());
        let mut search_offered = false;
        let mut auto_pick: Option<String> = None;
        // The catalog snapshot and the matcher (plan P1 gate: under 2 ms)
        let mut matcher_ms = 0.0_f64;
        if discovery {
            let mut exclude = tool_ids_to_compile.clone();
            exclude.extend(inline_tool_ids.iter().cloned());
            if let Some(ref sid) = request.session_id {
                exclude.extend(cluaiz_agents::SessionToolManager::suppressed_tool_ids(sid));
            }
            let matcher_started = std::time::Instant::now();
            let catalog = cluaiz_agents::ToolSearch::catalog(&exclude);
            let candidates = cluaiz_agents::ToolSearch::suggest(&catalog, &initial_user_query, previous_user_query.as_deref());
            matcher_ms = matcher_started.elapsed().as_secs_f64() * 1000.0;
            if !candidates.is_empty() {
                tracing::info!(
                    "🧰 [Tools] Suggested: {}",
                    candidates
                        .iter()
                        .map(|c| format!("{} {:?} {:?}", c.id, c.level, c.matched))
                        .collect::<Vec<_>>()
                        .join("; ")
                );
                hint_lines = cluaiz_agents::ToolSearch::hint_lines(&catalog, &candidates);
                suggested = cluaiz_agents::ToolSearch::candidates_json(&catalog, &candidates);
                if policy.auto_load == "on" && !request.preview {
                    auto_pick = cluaiz_agents::ToolSearch::auto_load_pick(&candidates).map(|c| c.id.clone());
                }
                // mcp_prewarm: the MCP server of the first card starts now, while the model reads
                // the prompt, so a load_tool that follows does not wait for it
                if policy.mcp_prewarm == "on" && !request.preview {
                    let first_card = candidates.iter().find(|c| c.level == cluaiz_agents::tool_search::Level::Card);
                    if let Some(entry) = first_card.and_then(|c| catalog.iter().find(|e| e.id == c.id)).filter(|e| e.category == "mcp") {
                        if let Ok(Some(tool)) = cluaiz_agents::ToolsEngine::get_tool(&entry.id) {
                            let (id, dir) = (entry.id.clone(), std::path::PathBuf::from(tool.local_dir));
                            tokio::spawn(async move {
                                let started = std::time::Instant::now();
                                match cluaiz_agents::McpClient::list_tools(&dir).await {
                                    Ok(tools) => tracing::info!("🔥 [Tools] Prewarmed MCP '{}' ({} functions) in {} ms", id, tools.len(), started.elapsed().as_millis()),
                                    Err(e) => tracing::warn!("⚠️ [Tools] Prewarm of MCP '{}' failed: {}", id, e),
                                }
                            });
                        }
                    }
                }
            } else if tool_ids_to_compile.is_empty()
                && !catalog.is_empty()
                && cluaiz_agents::tool_search::is_actionable(&initial_user_query)
            {
                hint_lines = format!("{}\n", cluaiz_core::prompts::text("tools.hint_find"));
                search_offered = true;
            }
            // From a chat's first message on while any tool is installed, whatever the message
            // says: the tool list is in the system prompt, and a list that changes at the second
            // message makes the model process the whole prompt again
            offer_meta_tools = !hint_lines.is_empty()
                || !tool_ids_to_compile.is_empty()
                || !inline_tool_ids.is_empty()
                || !catalog.is_empty()
                || !exclude.is_empty();
        }
        // Earlier messages not shown (adaptive / none): the model can look them up, also when
        // tool suggestions are off. Otherwise the memory functions only come along when tools are
        // in the prompt anyway: on a plain message ("tell me a story") a small model took them as
        // all it can do and refused. No words of the message decide it.
        let tool_meta = offer_meta_tools;
        // A small model (under 2B weights, `tool_budget`): only the client's own tools, the bound
        // ones and tool search; the Engine's other functions below are left out (run 77)
        let model_params = if tools_allowed && provider.is_none() && is_gguf {
            state.host.model_description().await.map(|d| d.n_params)
        } else {
            None
        };
        let lean_tools = super::tool_budget::lean(&policy.small_model_tools, model_params);
        let mut left_out: Vec<serde_json::Value> = Vec::new();
        // read_item, when the project has items the system prompt only lists; the memory functions
        // come along with it, as with any tool in the prompt
        let read_item_schema = project.as_ref().filter(|p| tools_allowed && p.has_unread()).and_then(|p| p.workspace.read_item_schema());
        // What the memory functions would come along with, before a small model leaves read_item out
        let read_item_wanted = read_item_schema.is_some();
        let read_item_schema = if lean_tools {
            left_out.extend(read_item_schema);
            None
        } else {
            read_item_schema
        };
        let project_read = read_item_schema.is_some();
        if project_read {
            offer_meta_tools = true;
        }
        let memory_room = tools_allowed && ledger_chat.is_some() && (history_hidden || tool_meta || read_item_wanted);
        // recall / open_memory, also for other chats when cross_chat is not deny
        let memory_tools = memory_room && (history_hidden || policy.cross_chat != "deny");
        // remember, in every chat the Engine keeps when notes are on (without it a model told
        // "remember this" answers "noted" and nothing is kept); the model decides when to call it
        let remember_tool = tools_allowed && ledger_chat.is_some() && policy.notes != "off";
        let task_tool = open_task.is_some() && ledger_chat.is_some() && tools_allowed;
        if lean_tools {
            if memory_tools {
                left_out.extend(super::recall::memory_schemas());
            }
            if remember_tool {
                left_out.push(super::recall::remember_schema());
                if policy.notes_change != "off" {
                    left_out.push(super::recall::forget_schema());
                }
            }
            if task_tool {
                left_out.push(super::recall::task_schema());
            }
        }
        let memory_tools = memory_tools && !lean_tools;
        let remember_tool = remember_tool && !lean_tools;
        let task_tool = task_tool && !lean_tools;
        if memory_tools {
            if hint_lines.is_empty() && history_hidden {
                hint_lines = format!("{}\n", cluaiz_core::prompts::text("chat.recall_hint"));
            }
            offer_meta_tools = true;
        }
        let mut meta_schemas = if tool_meta { cluaiz_agents::ToolSearch::meta_schemas() } else { Vec::new() };
        meta_schemas.extend(read_item_schema);
        if memory_tools {
            meta_schemas.extend(super::recall::memory_schemas());
        }
        if remember_tool {
            meta_schemas.push(super::recall::remember_schema());
            if policy.notes_change != "off" {
                meta_schemas.push(super::recall::forget_schema());
            }
            offer_meta_tools = true;
            if hint_lines.is_empty() {
                hint_lines = format!("{}\n", cluaiz_core::prompts::text("chat.remember_hint"));
            }
        }
        // task_update while a task is open
        if task_tool {
            meta_schemas.push(super::recall::task_schema());
            offer_meta_tools = true;
            if hint_lines.is_empty() {
                hint_lines = format!("{}\n", cluaiz_core::prompts::text("chat.task_hint"));
            }
        }

        // Saved automations that fit the message, offered as tools, and the ones offered earlier in this
        // chat (they stay, so the tool list in the prompt stays the same)
        let mut extension_tools = Vec::new();
        if tools_allowed && !lean_tools {
            let earlier = ledger.as_ref().map(|saved| saved.offered_automations.clone()).unwrap_or_default();
            let (offered, schemas) = super::automations::offer(state, &initial_user_query, previous_user_query.as_deref(), &earlier).await;
            if !offered.is_empty() {
                tracing::info!("🧩 [Automations] offered for this message: {:?}", offered.iter().map(|o| o.tool.as_str()).collect::<Vec<_>>());
                if let Some(line) = super::automations::hint(&offered) {
                    hint_lines.push_str(&format!("{}\n", line));
                }
                meta_schemas.extend(schemas);
                offer_meta_tools = true;
                extension_tools = offered;
            }
        }

        // agent_run, when the chat's session has agents (`agents.set`)
        let mut agent_tool = false;
        if tools_allowed && !lean_tools {
            if let Some(schema) = ledger_chat.as_deref().map(super::agent_tool::schema).transpose().map_err(|error| error_response(request, request_id, format!("The agent store could not be read: {error}"), "server_error", Some("agents_unavailable")))?.flatten() {
                meta_schemas.push(schema);
                offer_meta_tools = true;
                agent_tool = true;
            }
        }

        if project_read && hint_lines.is_empty() {
            hint_lines = format!("{}\n", cluaiz_core::prompts::text("workspace.read_item_hint"));
        }

        // Bound tools: whole schemas and whole skill instructions, or left out; never cut. With
        // native tool calls the schemas go to the template (`tools` in the envelope) instead.
        let mut system_tools = String::new();
        let mut template_tools: Vec<serde_json::Value> = Vec::new();
        if !compiled_tools.tools_xml.is_empty() || !compiled_tools.skill_instructions.is_empty() {
            let meta_chars: usize = meta_schemas.iter().map(|m| m.to_string().len() + 1).sum();
            let tools_budget = max_tool_chars.saturating_sub(
                tools_header.len() + tools_call_format.len() + workspace_note.len() + meta_chars,
            );
            let matched_skills = project
                .as_ref()
                .map(|p| p.workspace.matched_skills(&initial_user_query, previous_user_query.as_deref()))
                .unwrap_or_default();
            let (mut kept_schemas, dropped_tools) =
                compiled_tools.schemas_for(tools_budget, &initial_user_query, &matched_skills);
            if !dropped_tools.is_empty() {
                tracing::warn!(
                    "⚠️ [ChatHandler] Tool list exceeds the prompt budget ({} chars); left out: {:?}",
                    tools_budget, dropped_tools
                );
            }
            if native_tools {
                system_tools = workspace_note.trim_start().to_string();
                template_tools = kept_schemas;
            } else {
                kept_schemas.extend(meta_schemas.iter().cloned());
                let tools_xml = cluaiz_agents::prompt_compiler::tools_block(&kept_schemas);
                if !tools_xml.is_empty() {
                    system_tools = format!("{tools_header}{tools_xml}{tools_call_format}{workspace_note}");
                }
            }
            let instructions = &compiled_tools.skill_instructions;
            if !instructions.is_empty() {
                if system_tools.len() + instructions.len() + 7 <= max_tool_chars {
                    system_tools = [system_tools, instructions.clone()]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n\n---\n\n");
                } else {
                    tracing::warn!(
                        "⚠️ [ChatHandler] Skill instructions ({} chars) do not fit the {} chars left for tools; left out whole",
                        instructions.len(),
                        max_tool_chars.saturating_sub(system_tools.len())
                    );
                }
            }
        }

        // Native tool calls: every function the model may call this turn goes to the template:
        // bound tools, tools loaded earlier in the chat, and the Engine's own functions (load_tool,
        // recall, …), so the model calls all of them in its own format
        if native_tools && tools_allowed {
            if !inline_tool_ids.is_empty() {
                let loaded = cluaiz_agents::ToolPromptCompiler::compile_tools(&inline_tool_ids).await;
                template_tools.extend(loaded.function_schemas);
            }
            if offer_meta_tools {
                template_tools.extend(meta_schemas.iter().cloned());
            }
            template_tools = super::tool_turns::unique_functions(template_tools);
            if system_tools.is_empty() && !template_tools.is_empty() {
                system_tools = workspace_note.trim_start().to_string();
            }
        }

        if !client_schemas.is_empty() {
            if native_tools {
                template_tools.extend(client_schemas.iter().cloned());
                template_tools = super::tool_turns::unique_functions(template_tools);
            } else {
                let block = cluaiz_core::tool_calls::inline_tools(&client_schemas);
                system_tools = [system_tools, block]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
            }
        }

        // The hint goes into the current user message (not the system prompt), so the system
        // prompt and the earlier turns stay the same for the KV cache
        let mut hint = String::new();
        if !hint_lines.is_empty() {
            hint.push_str("<tools_hint>\n");
            hint.push_str(&hint_lines);
            if system_tools.is_empty() {
                hint.push_str(&cluaiz_core::prompts::render(
                    "tools.call_format_hint",
                    &[("tools", cluaiz_agents::prompt_compiler::tools_block(&meta_schemas).as_str()), ("workspace", workspace_note.trim_start())],
                ));
                hint.push('\n');
            }
            hint.push_str("</tools_hint>");
        }
        let tool_load_room = offer_meta_tools.then(|| max_tool_chars.saturating_sub(system_tools.len() + hint.len()));
        // auto_load: the one clear tool is loaded now, as if the model had called load_tool
        let mut auto_loaded = None;
        if let (Some(id), Some(room)) = (&auto_pick, tool_load_room) {
            let loaded = cluaiz_agents::ToolSearch::load(id, &[], &initial_user_query, room).await;
            if let Some(tool_id) = &loaded.loaded {
                tracing::info!("📦 [Tools] auto_load(\"{}\") before the model answers", tool_id);
                if let Some(ref sid) = request.session_id {
                    cluaiz_agents::SessionToolManager::update_session_tools(
                        sid,
                        vec![cluaiz_agents::SessionToolBinding { id: tool_id.clone(), turns: -1, inline: true, pinned: false, idle: 0 }],
                        Vec::new(),
                    );
                }
                if !template_tools.is_empty() {
                    let schemas = cluaiz_agents::ToolPromptCompiler::compile_tools(std::slice::from_ref(tool_id)).await.function_schemas;
                    template_tools = super::tool_turns::unique_functions([template_tools, schemas].concat());
                }
                let call = json!({ "name": cluaiz_agents::LOAD_TOOL_NAME, "arguments": { "id": tool_id } });
                auto_loaded = Some(cluaiz_agents::RecordedStep {
                    call_xml: format!("<tool_call>\n{}\n</tool_call>", call),
                    name: cluaiz_agents::LOAD_TOOL_NAME.to_string(),
                    result: loaded.text,
                });
            }
        }
        let left_out = super::tool_budget::function_names(&left_out);
        if lean_tools {
            tracing::info!(
                "🪶 [Tools] Small model ({} weights, under {}): only the client's tools, bound tools and tool search; left out: {:?} (context_policy small_model_tools: \"full\" keeps them)",
                model_params.unwrap_or_default(),
                super::tool_budget::SMALL_MODEL_PARAMS,
                left_out
            );
        }
        let tokens = cluaiz_agents::tool_search::tokens;
        let template_tools_text = template_tools.iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n");
        let (part_tokens, _) = count_tokens(&[&hint, &system_tools, &template_tools_text]);
        let tools_report = json!({
            "suggested": suggested,
            "search_offered": search_offered,
            "loaded_in_chat": inline_tool_ids.clone(),
            "bound": tool_ids_to_compile.clone(),
            "meta_tools": offer_meta_tools,
            "small_model": super::tool_budget::report(&policy.small_model_tools, model_params, lean_tools, &left_out),
            "auto_loaded": auto_loaded.as_ref().and(auto_pick.clone()),
            "hint_tokens": part_tokens[0],
            "system_tools_tokens": part_tokens[1],
            // Native tool calls: the schemas the template renders (counted as JSON)
            "format": if template_tools.is_empty() { "inline" } else { "native" },
            "template_tools_tokens": part_tokens[2],
            "conversation_tokens": conversation_tokens,
            "load_room_tokens": tool_load_room.map(tokens),
            "token_counts": if counted { "tokenizer" } else { "estimated from characters" },
            "estimate": "load costs and load room are estimated from characters"
        });
        let after_tools = std::time::Instant::now();

        context_plan::inject(&mut augmented_messages, &mut origin, &hint, &system_tools);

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
                    context_plan::compact(saved, &rendered.earlier_keys, &count_one, clear_at_least, over, &policy)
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
                        context_plan::render_history(&request.messages, Some(&compacted), tool_role, history_mode, policy.recent_turns_min);
                    augmented_messages = again.messages;
                    origin = again.origin;
                    context_plan::inject(&mut augmented_messages, &mut origin, "", &project_text);
                    context_plan::inject(&mut augmented_messages, &mut origin, "", &super::recall::notes_system(&z0_notes));
                    context_plan::inject(&mut augmented_messages, &mut origin, &hint, &system_tools);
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
        // The project's items that fit this message (`<context>`), and a `/<workflow>` message's
        // steps; each item goes once in a chat
        let mut project_sent = Vec::new();
        let mut workflow_run = None;
        if let Some(p) = &project {
            let earlier = if compaction.is_some() { Vec::new() } else { ledger.as_ref().map(|l| l.project_sent.clone()).unwrap_or_default() };
            let known = p.known(&earlier);
            let items = p.workspace.matched(&initial_user_query, previous_user_query.as_deref(), &known);
            let mut blocks = Vec::new();
            if let Some((key, request)) = p.workflow_request(&initial_user_query) {
                workflow_run = Some(key.clone());
                project_sent.push(key);
                blocks.push(request);
            }
            let items: Vec<_> = items.into_iter().filter(|item| !project_sent.contains(&cluaiz_agents::workspace::matching::key(item))).collect();
            if let Some((block, keys)) = p.workspace.context_block(&items, cluaiz_agents::workspace::budget_for(n_ctx_limit) / 2) {
                project_sent.extend(keys);
                blocks.insert(0, block);
            }
            if !blocks.is_empty() {
                let block = blocks.join("\n\n");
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
            plan_report["project"]["workflow"] = json!(workflow_run);
            plan_report["project"]["read_item"] = json!(project_read);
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
        let cancel_signal = progress
            .as_ref()
            .map(|p| p.cancellation())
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
            let (cancellation, observer) = (cancel_signal.clone(), progress.clone());
            // A disconnected preflight must not release the permit while spawn_blocking decodes.
            let (prepared, _) = lease
                .prepare(cancel_signal.clone(), async move {
                    prepare_authorized_media(
                        &owned_state,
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

        // Where the time before the first token goes (model load is reported on its own); also in
        // the context report, for the PERF suite
        let timing = json!({
            "preflight_ms": preflight_started.elapsed().as_millis() as u64,
            "model_load_ms": model_load_ms as u64,
            "registry_template_ms": before_tools.duration_since(after_load).as_millis() as u64,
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
            before_tools.duration_since(after_load).as_millis(),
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
            project: project.as_ref().map(|p| p.workspace.clone()),
            project_read,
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
                    Ok(prepared) => run.dispatch_prepared(prepared, &start, &self.active_think_mode, self.active_reasoning_effort, Arc::clone(&self.cancel_signal)).await,
                    Err(error) => cluaiz_runtime::HostResponse::Error(error.to_string()),
                };
            }
            return run.dispatch(pivot.unwrap_or(&self.start_prompt), &self.active_think_mode, self.active_reasoning_effort, Arc::clone(&self.cancel_signal)).await;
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
            )
            .await
        }
    }
}

/// Saves the chat's KV once its turn has ended: on `finish` at the normal end, or when dropped
/// (the client went away, or the answer ended early). Tool steps in between are not saved.
pub struct TurnMemory {
    state: Arc<crate::state::AppState>,
    chat: Option<String>,
}

impl TurnMemory {
    pub fn new(state: Arc<crate::state::AppState>, ctx: &PreparedChatContext) -> Self {
        // A provider's chat has no KV here to save
        Self { state, chat: ctx.chat_id.clone().filter(|_| ctx.provider.is_none()) }
    }

    /// Saves now, before anything that may unload the model (`keep_alive: 0`)
    pub async fn finish(mut self) {
        if let Some(chat) = self.chat.take().filter(|chat| !cluaiz_agents::memory::is_external(chat)) {
            self.state.host.save_session_kv(&chat).await;
        }
    }
}

impl Drop for TurnMemory {
    fn drop(&mut self) {
        if let Some(chat) = self.chat.take().filter(|chat| !cluaiz_agents::memory::is_external(chat)) {
            let state = Arc::clone(&self.state);
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move { state.host.save_session_kv(&chat).await });
            }
        }
    }
}

impl PreparedChatContext {
    /// The last generation's report: the provider's for a provider's model, else the loaded model's
    pub async fn last_context(&self, host: &cluaiz_runtime::EngineHost) -> Option<cluaiz_runtime::ContextReport> {
        match &self.provider {
            Some(run) => run.last_report(),
            None => host.last_context().await,
        }
    }

    /// `keep_alive: 0` unloads the loaded model; a provider's chat loaded none
    pub async fn unload_after(&self, host: &cluaiz_runtime::EngineHost) {
        if self.provider.is_none() {
            host.unload_model().await;
        }
    }
}

/// Field of a media pivot that marks the final answer without tools (`ToolTurns::final_answer`)
pub const FINAL_ANSWER_PIVOT: &str = "final_answer";

fn value_is_final_answer(pivot: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot))
        .is_ok_and(|value| value[FINAL_ANSWER_PIVOT] == true)
}

fn is_final_answer_pivot(pivot: Option<&str>) -> bool {
    pivot.is_some_and(value_is_final_answer)
}

/// The start prompt without its function schemas and `tool_choice`
fn without_tools(prompt: &str) -> String {
    let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(prompt) else {
        return prompt.to_string();
    };
    if let Some(fields) = envelope.as_object_mut() {
        fields.remove("tools");
        fields.remove("tool_choice");
    }
    envelope.to_string()
}

/// The functions of tools loaded in this answer, carried by a media pivot (`ToolTurns::media_pivot`)
fn loaded_functions(pivot: &serde_json::Value) -> Vec<serde_json::Value> {
    pivot
        .get(super::tool_turns::MEDIA_PIVOT_TOOLS)
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `tools` after the request's own: the functions of tools loaded in this answer (no repeats)
fn add_loaded_functions(tools: Option<&serde_json::Value>, loaded: Vec<serde_json::Value>) -> Option<serde_json::Value> {
    let own = tools.and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    if loaded.is_empty() {
        return tools.cloned();
    }
    Some(serde_json::Value::Array(super::tool_turns::unique_functions([own, loaded].concat())))
}

/// A provider's start prompt with the functions of tools loaded in this answer added to its tools
fn with_loaded_functions(prompt: &str, pivot: Option<&str>) -> String {
    let loaded = pivot
        .and_then(|pivot| serde_json::from_str::<serde_json::Value>(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot)).ok())
        .map(|pivot| loaded_functions(&pivot))
        .unwrap_or_default();
    if loaded.is_empty() {
        return prompt.to_string();
    }
    let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(prompt) else {
        return prompt.to_string();
    };
    if let Some(tools) = add_loaded_functions(envelope.get("tools"), loaded) {
        envelope["tools"] = tools;
    }
    envelope.to_string()
}

/// Regenerate full multimodal context; text-only KV pivot reuse cannot represent media embeddings.
pub fn media_continuation(
    prepared: &cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>,
    pivot: Option<&str>,
) -> anyhow::Result<cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>> {
    use anyhow::Context;
    let mut continued = prepared.clone();
    if let Some(pivot) = pivot {
        // `tool_choice` ("required", a named function) is for the request's first answer, as on
        // the text path (`ToolTurns::continuation`): kept, every step was forced to call again
        // until the repeat limit
        continued.tool_choice = None;
        // The final answer at the step or repeat limit (`ToolTurns::final_answer`) offers no tools
        if value_is_final_answer(pivot) {
            continued.tools = None;
        }
        let value: serde_json::Value =
            serde_json::from_str(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot))?;
        // A tool loaded with `load_tool` in this answer can be called in the next step, as on the
        // text path (`ToolTurns::continuation`); the final answer above has no tools
        if !value_is_final_answer(pivot) {
            continued.tools = add_loaded_functions(continued.tools.as_ref(), loaded_functions(&value));
        }
        let text = value
            .get("pivot_prompt")
            .and_then(|value| value.as_str())
            .context("Missing media tool continuation prompt")?;
        continued
            .messages
            .last_mut()
            .context("Media continuation has no messages")?
            .content
            .push(cluaiz_core::media::PreparedPart::Text {
                text: format!("\n{text}"),
            });
    }
    Ok(continued)
}

/// Puts `block` in front of a message's text (as a first text part for multi-part content)
/// `stream_options.include_usage` as OpenAI defines it: only `true` asks for the usage chunk
fn wants_usage(stream_options: Option<&serde_json::Value>) -> bool {
    stream_options
        .and_then(|options| options.get("include_usage"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// The `context_report` of a request: the tools chosen at the start and the tool meta-tool
/// calls made while answering
pub fn context_report(ctx: &PreparedChatContext, tool_events: &[serde_json::Value]) -> serde_json::Value {
    let mut tools = ctx.tools_report.clone();
    tools["events"] = serde_json::Value::Array(tool_events.to_vec());
    let report = json!({ "tools": tools, "plan": ctx.plan_report, "timing": ctx.timing });
    // Kept with the chat for GET /v1/chat/{id}/context/report/{request_id}
    if let Some(chat) = &ctx.chat_id {
        context_plan::remember(chat, &ctx.request_id, &report);
    }
    report
}

/// A tool meta-tool call for the report
pub fn tool_event(name: &str, payload: &str, result: &str) -> serde_json::Value {
    let args: serde_json::Value = serde_json::from_str(payload).unwrap_or_default();
    json!({
        "op": name,
        "target": args.get("id").or_else(|| args.get("query")).cloned(),
        "result_tokens": cluaiz_agents::tool_search::tokens(result.len()),
        "ok": !result.starts_with("No ") && !result.contains("does not fit") && !result.contains("needs about"),
    })
}

/// What the Engine added to the turn that just ended (its block and tool steps), the pinned notes
/// of the system prompt and the project items sent whole, so the next request renders the same
fn add_turn(ledger: &mut cluaiz_agents::ChatLedger, ctx: &PreparedChatContext, key: &str, steps: Vec<cluaiz_agents::RecordedStep>) {
    ledger.set_turn(cluaiz_agents::TurnRecord { key: key.to_string(), block: ctx.tool_hint.clone(), steps });
    ledger.notes = Some(ctx.z0_note_ids.clone());
    for automation in &ctx.extension_tools {
        if !ledger.offered_automations.contains(&automation.tool) {
            ledger.offered_automations.push(automation.tool.clone());
        }
    }
    for item in &ctx.project_sent {
        if !ledger.project_sent.contains(item) {
            ledger.project_sent.push(item.clone());
        }
    }
}

/// Records what the Engine added to the turn that just ended. Returns, for a chat the app keeps
/// (external storage), every event this request added, for the app to store.
pub fn record_turn(
    state: &Arc<AppState>,
    ctx: &PreparedChatContext,
    steps: Vec<cluaiz_agents::RecordedStep>,
    answer: &str,
    tool_events: &[serde_json::Value],
) -> Option<serde_json::Value> {
    let Some((chat, key)) = &ctx.ledger_turn else {
        if let Some((conversation, key)) = &ctx.live_turn {
            let mut ledger = super::live_ledger::get(*conversation).unwrap_or_default();
            add_turn(&mut ledger, ctx, key, steps);
            super::live_ledger::put(*conversation, ledger);
        }
        return None;
    };
    super::ingest_events::ingest_turn(chat, &steps, tool_events, ctx.plan_report.get("compaction"), answer, ctx.message_count, &ctx.resolved_model_name);
    // The Chat Map with this turn, ready for the next request
    super::recall::refresh_later(chat);
    let external = cluaiz_agents::memory::is_external(chat);
    // Idle-time card for this turn, written by the model while its KV is still hot (for an
    // external chat too: the card is an event in RAM and goes to the app with the next answer)
    if let (Some(model_path), false) = (&ctx.active_model_path, answer.trim().is_empty()) {
        if let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(&ctx.json_prompt) {
            if let Some(messages) = envelope.get_mut("messages").and_then(serde_json::Value::as_array_mut) {
                // The conversation as the next turn will render it: this turn's tool steps (put
                // back from the ledger), then the answer; so the next request reuses this KV
                for (role, content) in super::tool_turns::step_messages(&steps, ctx.tool_role) {
                    messages.push(json!({ "role": role, "content": content }));
                }
                messages.push(json!({ "role": "assistant", "content": answer }));
                super::background::enqueue(
                    state,
                    super::background::EnrichJob {
                        chat: chat.clone(),
                        envelope,
                        user_pos: ctx.message_count.saturating_sub(1),
                        answer_pos: ctx.message_count,
                        model_path: Some(model_path.clone()),
                        settings: Some(ctx.request_settings.clone()),
                        cold: false,
                        episode: None,
                        external,
                    },
                );
            }
        }
    }
    let mut ledger = cluaiz_agents::ChatLedger::get(chat);
    add_turn(&mut ledger, ctx, key, steps);
    ledger.bindings = cluaiz_agents::SessionToolManager::get_session_tools(chat);
    cluaiz_agents::ChatLedger::put(chat, ledger);
    // Every event the app has not had: this request's and answer's, and those added since the
    // last answer (an idle-time card, a note)
    external.then(|| json!(cluaiz_agents::memory::external::mem_store().undelivered(chat)))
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
