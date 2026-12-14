//! Step 1 of a chat request: the model. Provider or installed model, the request fields it can
//! honour, media admission, loading it, and what the loaded model says (context, template, thinking
//! tags). Moved from `prepare` unchanged.

use super::*;

pub(super) struct ResolveModelStep {
    pub(super) preflight_started: std::time::Instant,
    pub(super) foreground: super::super::background::Foreground,
    pub(super) send_telemetry: bool,
    pub(super) include_usage: bool,
    pub(super) target_slot: &'static str,
    pub(super) provider: Option<Arc<crate::providers::ProviderRun>>,
    pub(super) logit_bias: Vec<(i32, f32)>,
    pub(super) approval_mode: &'static str,
    pub(super) active_model_path: Option<PathBuf>,
    pub(super) resolved_model_name: String,
    pub(super) media_lease: Option<cluaiz_runtime::media_admission::MediaLease>,
    pub(super) settings: cluaiz_core::ActiveUserSettings,
    pub(super) is_gguf: bool,
    pub(super) document_images: bool,
    pub(super) model_load_ms: u128,
    pub(super) registry_ms: u128,
    pub(super) start_time: std::time::Instant,
    pub(super) after_load: std::time::Instant,
    pub(super) dynamic_context_limit: usize,
    pub(super) chat_tmpl: Option<String>,
    pub(super) dyn_think_start: Option<String>,
    pub(super) dyn_think_end: Option<String>,
}

pub(super) async fn resolve_model(state: &Arc<AppState>, request: &ExternalChatRequest, request_id: &str, progress: &Option<cluaiz_core::processing::ProcessingReporter>) -> Result<ResolveModelStep, axum::response::Response> {
    let preflight_started = std::time::Instant::now();
    // A chat request in flight: idle-time jobs stop and wait
    let foreground = super::super::background::Foreground::begin();
    super::super::background::ensure_started(state);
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
    let registry_started = std::time::Instant::now();
    let installed_registry = cluaiz_models::registry::InstalledStateRegistry::load();
    let registry_ms = registry_started.elapsed().as_millis();
    let selected_model = request.model.as_deref().filter(|id| !id.trim().is_empty());
    let mut active_model_path = if provider.is_none() && selected_model.is_none() {
        schema.active_slots.get(target_slot).and_then(|slot| slot.model_id.as_deref())
            .and_then(|id| crate::utils::slots::resolve_model_by_id_in(&installed_registry, id))
    } else {
        None
    };
    let mut resolved_model_name = "default-system-model".to_string();

    if let Some(run) = &provider {
        resolved_model_name = run.target.full_name();
        tracing::info!("🤖 [API] {} answers at the provider {}", resolved_model_name, run.target.provider);
    } else if let Some(ref m_id) = request.model {
        if !m_id.trim().is_empty() {
            if let Some(explicit_path) = crate::utils::slots::resolve_model_by_id_in(&installed_registry, m_id) {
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
        for (id, entry) in &installed_registry.installed_models {
            if entry.category == "chat" {
                if let Some(p) = crate::utils::slots::resolve_model_by_id_in(&installed_registry, id) {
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
                    Some(vocabulary) => super::super::types::check_vocabulary(&logit_bias, vocabulary),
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

    Ok(ResolveModelStep { preflight_started, foreground, send_telemetry, include_usage, target_slot, provider, logit_bias, approval_mode, active_model_path, resolved_model_name, media_lease, settings, is_gguf, document_images, model_load_ms, registry_ms, start_time, after_load, dynamic_context_limit, chat_tmpl, dyn_think_start, dyn_think_end })
}
