//! Loading a model for the Engine host: the attempts with their placement, the load history
//! and the GPU peak it learns. Moved here from `host.rs` unchanged.

use super::*;

impl EngineHost {
    /// Loads, and writes the action to the load history (`load_history`) unless the model was
    /// resident already
    pub(super) async fn load_model_inner(
        &self,
        model_id: &str,
        model_path: &str,
        plan: &ExecutionPlan,
        settings: &ActiveUserSettings,
        cause: load_history::Cause,
    ) -> anyhow::Result<ExecutionPlan> {
        let started = std::time::Instant::now();
        let result = self.load_model_attempts(model_id, model_path, plan, settings).await;
        let ms = started.elapsed().as_millis() as u64;
        let event = LoadEvent { model: model_id.to_string(), ms: Some(ms), ..Default::default() };
        let record = load_history::Record {
            action: Some(load_history::Action::Load),
            cause: Some(cause),
            model: model_id.to_string(),
            file: model_path.to_string(),
            file_bytes: std::fs::metadata(model_path).ok().map(|m| m.len()),
            ms,
            ..Default::default()
        };
        match &result {
            Ok((_, facts)) if facts.attempts == 0 => {}
            Ok((loaded, facts)) => {
                *self.active_model_id.lock().await = Some(model_id.to_string());
                load_events::publish(LoadEvent {
                    kind: Some(load_events::Kind::Loaded),
                    attempt: Some(facts.attempts),
                    vram_taken_gb: facts.vram_taken_gb.map(|gb| (gb * 100.0).round() / 100.0),
                    ..event_with_plan(event, loaded)
                });
                load_history::append(load_history::Record {
                outcome: Some(load_history::Outcome::Ok),
                attempts: Some(facts.attempts),
                error: facts.first_error.clone(),
                vram_taken_gb: facts.vram_taken_gb.map(|gb| (gb * 100.0).round() / 100.0),
                ..with_plan(record, loaded)
                })
            }
            Err(error) => {
                let refused = error.downcast_ref::<PlacementRefused>().is_some();
                load_events::publish(LoadEvent {
                    kind: Some(if refused { load_events::Kind::Refused } else { load_events::Kind::Failed }),
                    detail: Some(format!("{error:#}")),
                    ..event_with_plan(event, plan)
                });
                load_history::append(load_history::Record {
                    outcome: Some(if refused { load_history::Outcome::Refused } else { load_history::Outcome::Failed }),
                    error: Some(format!("{error:#}")),
                    ..with_plan(record, plan)
                })
            }
        }
        result.map(|(loaded, _)| loaded)
    }

    /// The load itself, retried in smaller placements (at most 3 loads) when llama.cpp fails on the GPU
    pub(super) async fn load_model_attempts(
        &self,
        model_id: &str,
        model_path: &str,
        plan: &ExecutionPlan,
        settings: &ActiveUserSettings,
    ) -> anyhow::Result<(ExecutionPlan, LoadFacts)> {
        let geometry = cluaiz_models::GgufProber::probe_geometry(std::path::Path::new(model_path))?;
        let mut hw = crate::host::native_load::gguf_hardware();

        // The plan carries the exact llama.cpp values; nothing is re-derived here
        let target_fp = Self::load_key(model_path, settings);

        // Same model with the same load-time settings is already resident: nothing to do
        {
            let llama_guard = self.active_session.lock().await;
            let fp_guard = self.active_fingerprint.lock().await;
            if llama_guard.is_some() && fp_guard.as_deref() == Some(&target_fp) {
                return Ok((plan.clone(), LoadFacts::default()));
            }
        }

        // Plan banner: kept for the CLI's plan view and written to the log
        self.record_plan_report(plan.format_telemetry_banner(&geometry, &hw, settings))
            .await;

        if !plan.is_feasible() {
            return Err(PlacementRefused(plan.explanation.clone()).into());
        }

        // 🛡️ CRITICAL VRAM HYGIENE: Unload previous model before allocating new one!
        // Prevents two models from colliding simultaneously in physical VRAM.
        self.unload_model_inner().await;

        load_events::publish(LoadEvent {
            kind: Some(load_events::Kind::Started),
            attempt: Some(1),
            ..event_with_plan(LoadEvent { model: model_id.to_string(), ..Default::default() }, plan)
        });
        let mut dna_guard = self.dna.lock().await;
        let first = observed_load(model_id, 1, || load_with_plan(model_path, plan, settings, &hw, &mut dna_guard));
        drop(dna_guard);
        // A load that fails on the GPU (most often the KV cache or a compute buffer that did not fit)
        // is planned again: the miss is recorded, so the planner keeps that much more free on this
        // GPU for this model and settings, and the next, smaller candidate is tried (plan §5.4). At
        // most `MAX_LOAD_ATTEMPTS` loads; the weight file is in the system's cache after the first,
        // so a retry costs seconds.
        // Only a failure of memory is retried: for any other reason (a file llama.cpp cannot run,
        // a drafter model that needs its main model) a smaller placement fails the same way. The
        // error names every placement tried and llama.cpp's own reason.
        let mut facts = LoadFacts { attempts: 1, ..Default::default() };
        let mut tried = plan.clone();
        let mut outcome = first;
        let mut failures: Vec<String> = Vec::new();
        let llama = loop {
            let error = match outcome {
                Ok(llama) => break llama,
                Err(error) => error,
            };
            failures.push(format!("{}: {error:#}", placement_line(&tried)));
            let memory = error
                .downcast_ref::<llama_engine::native::load_steps::LoadFailure>()
                .is_none_or(|failure| failure.is_memory());
            if !memory {
                return Err(anyhow::anyhow!(
                    "llama.cpp could not load the model ({}); this is not a lack of memory, so no smaller placement was tried",
                    failures.join("; ")
                ));
            }
            if facts.attempts >= MAX_LOAD_ATTEMPTS {
                return Err(anyhow::anyhow!("{} loads failed, each smaller: {}", facts.attempts, failures.join("; ")));
            }
            let live = crate::host::native_load::gguf_hardware();
            let free_before = hw.gpus.first().map_or(0.0, |g| g.vram_available_gb);
            let Some(next) = Planner::after_failed_load(&tried, &geometry, free_before, &live, settings) else {
                return Err(anyhow::anyhow!("{} (no smaller placement to try)", failures.join("; ")));
            };
            crate::vram_use::save();
            facts.attempts += 1;
            tracing::warn!(
                "⚠️ [EngineHost] Load failed with {} ({error:#}); retry {} of {}: {}",
                placement_line(&tried), facts.attempts, MAX_LOAD_ATTEMPTS, placement_line(&next)
            );
            load_events::publish(LoadEvent {
                kind: Some(load_events::Kind::Retry),
                attempt: Some(facts.attempts),
                detail: Some(format!("{error:#}")),
                ..event_with_plan(LoadEvent { model: model_id.to_string(), ..Default::default() }, &next)
            });
            self.record_plan_report(next.format_telemetry_banner(&geometry, &live, settings)).await;
            facts.first_error.get_or_insert_with(|| format!("{error:#}"));
            // What the next load takes is measured from what is free now
            hw = live;
            let attempt = facts.attempts;
            let mut dna_guard = self.dna.lock().await;
            outcome = observed_load(model_id, attempt, || load_with_plan(model_path, &next, settings, &hw, &mut dna_guard));
            drop(dna_guard);
            tried = next;
        };
        let retried_plan;
        let plan = if facts.attempts > 1 {
            retried_plan = ExecutionPlan {
                explanation: format!(
                    "{} | load retry {}: the planned placement ({} GPU layers, n_cpu_moe {}, {} tokens) failed to load; the miss was recorded",
                    tried.explanation, facts.attempts, plan.n_gpu_layers, plan.n_cpu_moe, plan.context_window
                ),
                ..tried
            };
            &retried_plan
        } else {
            plan
        };
        let n_gpu_layers = plan.n_gpu_layers;
        let n_ctx = plan.context_window as u32;

        let mut loaded_plan = plan.clone();
        let fell_back = llama.n_gpu_layers_loaded != plan.n_gpu_layers;
        if fell_back {
            // The planned placement did not fit: it needed at least all the VRAM that was free, so
            // the next plan for this model and settings leaves room for that and does not fail again
            // A plan larger than the free VRAM (user settings) says nothing: its gap would be negative
            let free = hw.gpus.first().map_or(0.0, |g| g.vram_available_gb);
            if plan.vram_budget_gb <= free && cluaiz_plan::margin::record(&geometry, settings, free - plan.vram_budget_gb) {
                crate::vram_use::save();
            }
            tracing::warn!(
                "⚠️ [EngineHost] llama.cpp could not load the planned n_gpu_layers {}; loaded with {} instead",
                plan.n_gpu_layers, llama.n_gpu_layers_loaded
            );
            loaded_plan.n_gpu_layers = llama.n_gpu_layers_loaded;
            if llama.n_gpu_layers_loaded == 0 {
                loaded_plan.selected_tier = cluaiz_plan::PlacementTier::CpuOnly;
            }
            loaded_plan.explanation = format!(
                "{} | load fallback: planned n_gpu_layers {} failed in llama.cpp, running with {} (memory numbers above are the plan's)",
                plan.explanation, plan.n_gpu_layers, llama.n_gpu_layers_loaded
            );
        }

        // The context of one request: one slot's part (the whole context with one slot)
        let actual_n_ctx = llama.n_ctx;
        cluaiz_core::set_active_context(Some((model_path.to_string(), actual_n_ctx)));
        let created = actual_n_ctx.saturating_mul(llama.n_slots);
        if created != n_ctx {
            tracing::warn!(
                "⚠️ [EngineHost] Planned n_ctx {} but llama.cpp created {} ({} slots of {})",
                n_ctx,
                created,
                llama.n_slots,
                actual_n_ctx
            );
        }
        let post_hw = cluaiz_hw::HardwareProber::with_live_memory();
        let post_free_vram = post_hw
            .gpus
            .first()
            .map(|g| g.vram_available_gb)
            .unwrap_or(0.0);
        let pre_free_vram = hw.gpus.first().map(|g| g.vram_available_gb).unwrap_or(0.0);
        let vram_delta = (pre_free_vram - post_free_vram).max(0.0);

        // Post-load check: VRAM llama.cpp really took vs what the plan predicted
        // After a load fallback the plan's numbers are not what was loaded: nothing to compare
        if n_gpu_layers != 0 && !hw.gpus.is_empty() && !fell_back {
            tracing::info!(
                "🔍 [EngineHost] VRAM planned {:.2} GB, taken {:.2} GB | n_ctx planned {} created {} | n_gpu_layers {} n_cpu_moe {}",
                plan.vram_budget_gb, vram_delta, n_ctx, actual_n_ctx, n_gpu_layers, plan.n_cpu_moe
            );
            if vram_delta < 0.05 {
                tracing::warn!("⚠️ [EngineHost] GPU layers requested but VRAM did not change: is the CUDA backend compiled in?");
            } else if cluaiz_plan::margin::looks_spilled(plan.vram_budget_gb, pre_free_vram, post_free_vram) {
                // The free VRAM did not drop by what the model took (shared memory), so its size is
                // not known; it needed at least all that was free, which the planner keeps free for
                // this model from now on (a plan larger than the free VRAM, from user settings, says nothing)
                let needed = plan.vram_budget_gb <= pre_free_vram
                    && cluaiz_plan::margin::record(&geometry, settings, pre_free_vram - plan.vram_budget_gb);
                if needed {
                    crate::vram_use::save();
                }
                tracing::warn!(
                    "⚠️ [EngineHost] The GPU is full after the load ({:.2} GB free, plan {:.2} GB, {:.2} GB was free): it may be using shared system memory; kept as needing all that was free",
                    post_free_vram, plan.vram_budget_gb, pre_free_vram
                );
            } else {
                // What the model took beyond the estimate (llama.cpp buffers, the GPU pool after the
                // full-batch warmup): the planner adds it next time instead of a fixed margin
                cluaiz_plan::margin::record(&geometry, settings, vram_delta - plan.vram_budget_gb);
                crate::vram_use::save();
                facts.vram_taken_gb = Some(vram_delta);
                *self.gpu_use.lock().await = Some(GpuUse {
                    key: cluaiz_plan::margin::pool_key(&geometry, settings),
                    free_before_gb: pre_free_vram,
                    planned_gb: plan.vram_budget_gb,
                });
            }
            if vram_delta > plan.vram_budget_gb + plan.vram_buffer_gb {
                tracing::warn!(
                    "⚠️ [EngineHost] Took {:.2} GB VRAM, more than plan + buffer ({:.2} GB): {}",
                    vram_delta, plan.vram_budget_gb + plan.vram_buffer_gb,
                    // Only the Windows driver spills VRAM into shared system memory; elsewhere the next allocation fails
                    if cfg!(windows) { "Windows may move the rest to shared GPU memory" } else { "a later allocation may run out of VRAM" }
                );
            }
        }

        let mut llama_guard = self.active_session.lock().await;
        let session = NativeSession::new(llama)?;
        *self.vocab.write().unwrap_or_else(|e| e.into_inner()) =
            Some(TokenCounter { vocab: session.vocab(), counted: Default::default() });
        self.slots.store(session.slots(), std::sync::atomic::Ordering::Release);
        self.mtp.store(session.has_mtp(), std::sync::atomic::Ordering::Release);
        let (desc, size_bytes, n_params) = session.describe();
        *self.description.write().unwrap_or_else(|e| e.into_inner()) = Some(ModelDescription { desc, size_bytes, n_params });
        {
            let dna = self.dna.lock().await;
            let tag = |t: &str| Some(t.to_string()).filter(|t| !t.is_empty());
            *self.template_tags.write().unwrap_or_else(|e| e.into_inner()) =
                Some((dna.chat_template.clone(), (tag(&dna.think_tag_schema), tag(&dna.think_end_schema))));
        }
        *llama_guard = Some(session);

        let mut path_guard = self.active_model_path.lock().await;
        *path_guard = Some(model_path.to_string());

        let mut fp_guard = self.active_fingerprint.lock().await;
        *fp_guard = Some(target_fp);

        let mut tokens_guard = self.last_prefilled_tokens.lock().await;
        tokens_guard.clear();
        *self.memory_owner.lock().await = None;

        tracing::info!(
            "✅ [EngineHost] Model successfully loaded into unified process space: {}",
            model_path
        );
        Ok((loaded_plan, facts))
    }

    /// The GPU pool of a loaded model keeps growing with longer prompts after the load-time
    /// measurement. Before each request the model's use so far is measured again and the planner
    /// learns the larger value. Skipped while another model of this process is resident, whose
    /// memory would be counted as this one's.
    pub(super) async fn learn_gpu_peak(&self) {
        let Some(gpu) = self.gpu_use.lock().await.clone() else { return };
        let others = self.speech.resident_model().is_some()
            || self.embeddings.resident_model().is_some()
            || self.onnx.any_resident().await;
        if others {
            return;
        }
        let free_now = cluaiz_hw::HardwareProber::with_live_memory().gpus.first().map_or(0.0, |g| g.vram_available_gb);
        if cluaiz_plan::margin::looks_spilled(gpu.planned_gb, gpu.free_before_gb, free_now) {
            return;
        }
        let gap = (gpu.free_before_gb - free_now) - gpu.planned_gb;
        if cluaiz_plan::margin::record_key(&gpu.key, gap) {
            tracing::info!("📏 [EngineHost] The loaded model now takes {:+.2} GB over its estimate; learned for its next load", gap);
            crate::vram_use::save();
        }
    }

    pub(super) async fn record_plan_report(&self, banner: String) {
        tracing::info!("{}", banner);
        *self.plan_report.lock().await = Some(banner);
    }
}
