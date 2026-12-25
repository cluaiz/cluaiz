//! Running one request on the loaded model, alone or in shared steps (`batch_host`). Moved
//! here from `host.rs` unchanged.

use super::*;
use crate::text_queue::TextQueue;

impl EngineHost {
    pub(super) async fn dispatch_request(
        &self,
        request: GenerationRequest,
        max_tokens: usize,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
        skip: Option<Arc<std::sync::atomic::AtomicBool>>,
        context: Option<GenerationContext>,
    ) -> HostResponse {
        let (request, context) = match self.dispatch_to_runner(request, max_tokens, cancel.clone(), skip.clone(), context).await {
            Ok(response) => return response,
            Err(own) => own,
        };
        let mut context = match context {
            Some(context) => Some(context.lock_owned().await),
            None => None,
        };
        if let Some(report) = context.as_deref_mut() {
            *report = None;
        }
        // More than one slot: a text request shares the model's steps with others (`batch_host`).
        // Media and continuations run alone, after the running requests (`Queue::exclusive`). So does a
        // request on an MTP model while nobody else runs, waits or runs alone (`Queue::alone` claims the
        // model in the same check): MTP's drafter follows one sequence, and one user keeps its speed;
        // with others present it shares the steps without drafting.
        let shared_steps = self.slots.load(std::sync::atomic::Ordering::Acquire) > 1;
        let alone = match &request {
            GenerationRequest::Text { prompt, .. }
                if shared_steps && self.mtp.load(std::sync::atomic::Ordering::Acquire) && !prompt.starts_with("[PIVOT_CONTINUE]") =>
            {
                self.batch.alone()
            }
            _ => None,
        };
        let request = match request {
            GenerationRequest::Text { prompt, expected_key, media_lease, .. } if shared_steps && alone.is_none() && !prompt.starts_with("[PIVOT_CONTINUE]") => {
                return self.dispatch_shared(prompt, expected_key, media_lease, max_tokens, cancel, skip, context).await;
            }
            other => other,
        };
        let (tx, rx) = mpsc::channel::<String>(128);
        let text = TextQueue::new(tx);
        let shared = shared_steps.then(|| self.batch_shared());

        let llama_arc = self.active_session.clone();
        let path_arc = self.active_model_path.clone();
        let fingerprint_arc = self.active_fingerprint.clone();
        let dna_arc = self.dna.clone();
        let tokens_arc = self.last_prefilled_tokens.clone();
        let timings_arc = self.last_timings.clone();
        let thinking_arc = self.last_thinking.clone();
        let context_arc = self.last_context.clone();
        let owner_arc = self.memory_owner.clone();
        let unsaved_arc = self.unsaved_chat.clone();
        let plan_arc = self.current_plan.clone();

        tokio::task::spawn_blocking(move || {
            // With slots, this request runs alone: after the shared-step requests, before new ones
            let _gate = shared.map(|shared| match alone {
                Some(exclusive) => batch_host::Gate::held(shared, exclusive),
                None => batch_host::Gate::take(shared),
            });
            let mut llama_guard = llama_arc.blocking_lock();
            if let Some(ref mut llama) = *llama_guard {
                let dna_guard = dna_arc.blocking_lock();
                let mut tokens_guard = tokens_arc.blocking_lock();
                let expected_key = match &request {
                    GenerationRequest::Text { expected_key, .. } => expected_key.as_deref(),
                    GenerationRequest::Media(media) => Some(media.expected_key.as_str()),
                };
                if expected_key
                    .is_some_and(|key| fingerprint_arc.blocking_lock().as_deref() != Some(key))
                    || cancel
                        .as_ref()
                        .is_some_and(|signal| signal.load(std::sync::atomic::Ordering::Acquire))
                {
                    // A request cancelled before it ran never touched the KV: its token list stays
                    // valid, so the next request still reuses the cache
                    let cancelled = cancel
                        .as_ref()
                        .is_some_and(|signal| signal.load(std::sync::atomic::Ordering::Acquire));
                    if !cancelled {
                        tokens_guard.clear();
                    }
                    *timings_arc.blocking_lock() = None;
                    *thinking_arc.blocking_lock() = None;
                    *context_arc.blocking_lock() = None;
                    let message = if cancel
                        .as_ref()
                        .is_some_and(|signal| signal.load(std::sync::atomic::Ordering::Acquire))
                    {
                        "Request cancelled before execution"
                    } else {
                        "Model/configuration changed before execution; retry"
                    };
                    text.fail(message);
                    return;
                }

                // Saved KV: when this session is not the one in the context, restore its saved KV
                let memory = cluaiz_core::Settings::current().kv;
                let (chat, pivot, persist) = match &request {
                    GenerationRequest::Text { chat, prompt, persist, .. } => {
                        (chat.clone(), prompt.starts_with("[PIVOT_CONTINUE]"), *persist)
                    }
                    GenerationRequest::Media(media) => (media.chat.clone(), false, true),
                };
                let model_path = path_arc.blocking_lock().clone().unwrap_or_default();
                let memory_key = blocking_memory_key(&plan_arc, &fingerprint_arc, &model_path);
                if memory.enabled && !pivot {
                    let mut owner = owner_arc.blocking_lock();
                    if *owner != chat {
                        if let Some(id) = &chat {
                            match crate::session_kv::restore(llama, id, &memory_key) {
                                Ok(Some(tokens)) => {
                                    tracing::info!(
                                        "💾 [SessionKv] Restored the KV of session {} from disk ({} text tokens)",
                                        id,
                                        tokens.len()
                                    );
                                    *tokens_guard = tokens;
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    tracing::warn!(
                                        "💾 [SessionKv] Could not restore the KV of session {}: {}",
                                        id,
                                        e
                                    );
                                    tokens_guard.clear();
                                }
                            }
                        }
                        *owner = chat.clone();
                    }
                }

                let pieces = text.clone();
                llama.set_cancel_control(cancel.clone());
                let mut fault = crate::fault::Fault::of(match &request {
                    GenerationRequest::Text { prompt, .. } => prompt,
                    GenerationRequest::Media(_) => "",
                });
                let callback = Box::new(move |token: String| {
                    if cancel
                        .as_deref()
                        .unwrap_or(&cluaiz_core::GLOBAL_CANCEL_SIGNAL)
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        return false;
                    }
                    fault.piece();
                    pieces.push(token)
                });

                llama.set_reasoning_control(skip);
                let is_media = matches!(request, GenerationRequest::Media(_));
                let result = match request {
                    GenerationRequest::Text {
                        prompt,
                        media_lease,
                        ..
                    } => {
                        let _lease = media_lease;
                        llama.stream_text(&prompt, max_tokens, &dna_guard, &tokens_guard, callback)
                    }
                    GenerationRequest::Media(media) => {
                        let MediaGeneration {
                            request,
                            settings,
                            progress,
                            media_lease,
                            ..
                        } = *media;
                        let _lease = media_lease;
                        llama.set_processing_progress(progress);
                        tokens_guard.clear();
                        (|| -> anyhow::Result<Vec<i32>> {
                            let model_path = path_arc.blocking_lock().clone().ok_or_else(|| {
                                anyhow::anyhow!("Loaded model identity is unavailable")
                            })?;
                            media_generation::execute(
                                llama,
                                std::path::Path::new(&model_path),
                                request,
                                &settings,
                                max_tokens,
                                &dna_guard,
                                callback,
                            )
                        })()
                    }
                };
                llama.set_reasoning_control(None);
                llama.set_processing_progress(None);
                let succeeded = result.is_ok();
                match result {
                    Ok(new_tokens) => {
                        // Media embeddings hold KV positions no text token list describes: the next
                        // text request starts from an empty cache instead of matching a wrong prefix
                        *tokens_guard = if is_media { Vec::new() } else { new_tokens };
                        // Stored before the queue drops, so it is ready when the stream ends
                        let (timings, thinking) = (Some(llama.timings()), llama.thinking_report());
                        *timings_arc.blocking_lock() = timings;
                        *thinking_arc.blocking_lock() = thinking.clone();
                        let report = llama.context_report().map(|report| ContextReport { timings, thinking, ..report });
                        if let Some(context) = context.as_deref_mut() {
                            *context = report.clone();
                        }
                        *context_arc.blocking_lock() = report;
                    }
                    Err(e) => {
                        // A request refused for its size never touched the KV: its token list stays valid
                        if !e.is::<llama_engine::ContextExceeded>() {
                            tokens_guard.clear();
                        }
                        *timings_arc.blocking_lock() = None;
                        *thinking_arc.blocking_lock() = None;
                        *context_arc.blocking_lock() = None;
                        text.fail(e);
                    }
                }
                // The answer is complete for the client; then the chat's KV is saved for later turns
                // (now, or once at the end of the turn for a step with `persist: false`)
                drop(context);
                drop(text);
                let mut unsaved = unsaved_arc.blocking_lock();
                *unsaved = None;
                if let (true, true, Some(id)) = (succeeded, memory.enabled, &chat) {
                    if persist {
                        save_chat_kv(llama, id, &tokens_guard, &memory_key, &model_path, &memory);
                    } else {
                        *unsaved = Some(id.clone());
                    }
                }
            } else {
                text.fail("No model loaded in EngineHost");
            }
            // The session lock goes before the gate opens for the scheduler
            drop(llama_guard);
        });

        HostResponse::TokenStream(rx)
    }

    /// A text request for the shared steps: checked like one that runs alone, then queued for a slot
    pub(super) async fn dispatch_shared(
        &self,
        prompt: String,
        expected_key: Option<String>,
        media_lease: Option<crate::media_admission::MediaLease>,
        max_tokens: usize,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
        skip: Option<Arc<std::sync::atomic::AtomicBool>>,
        context: Option<tokio::sync::OwnedMutexGuard<Option<ContextReport>>>,
    ) -> HostResponse {
        let (tx, rx) = mpsc::channel::<String>(128);
        let changed = match &expected_key {
            Some(key) => self.active_fingerprint.lock().await.as_deref() != Some(key.as_str()),
            None => false,
        };
        if changed || cancel.as_ref().is_some_and(|signal| signal.load(std::sync::atomic::Ordering::Acquire)) {
            let message = if changed { "Model/configuration changed before execution; retry" } else { "Request cancelled before execution" };
            let _ = tx.send(error_token(message)).await;
            return HostResponse::TokenStream(rx);
        }
        // The first slot's KV is the shared steps' now: the token list and saved-KV owner of a request
        // alone no longer describe it
        self.last_prefilled_tokens.lock().await.clear();
        *self.memory_owner.lock().await = None;
        let reports = batch_host::Reports { timings: self.last_timings.clone(), thinking: self.last_thinking.clone(), context: self.last_context.clone(), request_context: context };
        let keep = media_lease.map(|lease| Box::new(lease) as Box<dyn std::any::Any + Send>);
        let job = batch_host::text_job(prompt, expected_key, max_tokens, cancel, skip, TextQueue::new(tx), reports, keep);
        batch_host::submit(&self.batch_shared(), job);
        HostResponse::TokenStream(rx)
    }
}
