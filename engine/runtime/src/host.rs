//! 🏛️ Single Engine Host (`engine/runtime`)
//! Central model host governing active execution plans and streaming sessions.

use cluaiz_core::ActiveUserSettings;
use cluaiz_core::{chat::ChatEnvelope, media::PreparedPart};
use cluaiz_hw::SystemInfo;
use cluaiz_models::types::StructuralDNA;
use cluaiz_models::ModelGeometry;
use cluaiz_plan::{ExecutionPlan, Planner};
use llama_engine::native::session::NativeSession;
use llama_engine::{
    extract_thinking_tags_native, ContextReport, GenerationTimings, ThinkingReport,
};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};

#[path = "batch_host.rs"]
mod batch_host;
#[path = "media_generation.rs"]
mod media_generation;
#[path = "native_load.rs"]
pub(crate) mod native_load;
use native_load::load_with_plan;
use crate::load_events::{self, LoadEvent};
use crate::load_history;

enum GenerationRequest {
    Text {
        prompt: String,
        expected_key: Option<String>,
        media_lease: Option<crate::media_admission::MediaLease>,
        /// Session the request belongs to (the API's session_id), for its saved KV on disk
        chat: Option<String>,
        /// Save the chat's KV right after this generation. False for the steps of a turn: the
        /// API saves once when the turn ends (`save_session_kv`).
        persist: bool,
    },
    Media(Box<MediaGeneration>),
}
// Keep the large media/options payload out of every legacy text request's enum slot.
struct MediaGeneration {
    request: ChatEnvelope<Vec<PreparedPart>>,
    expected_key: String,
    settings: ActiveUserSettings,
    progress: Option<cluaiz_core::processing::ProcessingReporter>,
    media_lease: Option<crate::media_admission::MediaLease>,
    chat: Option<String>,
}

/// No placement fits the free memory (the plan's explanation says how much is missing). Answered as
/// "not enough memory right now", not as an engine failure.
#[derive(Debug)]
pub struct PlacementRefused(pub String);

impl std::fmt::Display for PlacementRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlacementRefused {}

pub enum HostResponse {
    TokenStream(mpsc::Receiver<String>),
    Completed(String),
    Error(String),
}

/// A failed generation ends its token stream with one token in this form (see `stream_error`).
fn error_token(message: impl std::fmt::Display) -> String {
    format!("[ERROR: {}]", message)
}

/// The error message when `token` is the stream's error token, else None.
pub fn stream_error(token: &str) -> Option<&str> {
    token
        .strip_prefix("[ERROR: ")
        .and_then(|t| t.strip_suffix(']'))
}

/// llama.cpp's description of the loaded model, the values llama-bench prints.
#[derive(Debug, Clone)]
pub struct ModelDescription {
    /// e.g. "qwen3 4B Q4_K - Medium" (llama_model_desc)
    pub desc: String,
    pub size_bytes: u64,
    pub n_params: u64,
}

pub struct EngineHost {
    /// Acquired before chat attachment decoding; retained through all buffer owners.
    pub media_admission: crate::media_admission::MediaAdmission,
    /// Audio sessions have their own lifecycle and never evict the chat owner.
    pub onnx: crate::onnx_host::OnnxHost,
    /// Pooled GGUF embeddings have separate state and never overwrite chat KV.
    pub embeddings: crate::embedding_host::EmbeddingHost,
    /// GGUF speech models (llama.cpp audio generation), also apart from the chat owner.
    pub speech: crate::speech_host::SpeechHost,
    pub current_plan: Arc<Mutex<Option<ExecutionPlan>>>,
    /// Settings the loaded model was loaded with (user settings + request llama params)
    pub loaded_settings: Arc<Mutex<Option<ActiveUserSettings>>>,
    active_session: Arc<Mutex<Option<NativeSession>>>,
    /// Serialize load/unload transitions, including native allocations before publication.
    model_transition: Arc<Mutex<()>>,
    /// Idle ONNX, speech and embedding models, freed for the chat or for each other
    room: crate::media_room::MediaRoom,
    pub active_model_path: Arc<Mutex<Option<String>>>,
    /// Installed id of the loaded chat model, for the load history
    active_model_id: Arc<Mutex<Option<String>>>,
    pub active_fingerprint: Arc<Mutex<Option<String>>>,
    pub dna: Arc<Mutex<StructuralDNA>>,
    pub last_prefilled_tokens: Arc<Mutex<Vec<i32>>>,
    /// llama.cpp timings of the last finished generation
    pub last_timings: Arc<Mutex<Option<GenerationTimings>>>,
    /// Thinking budget and use of the last finished generation
    pub last_thinking: Arc<Mutex<Option<ThinkingReport>>>,
    /// What the context rules did in the last finished generation
    pub last_context: Arc<Mutex<Option<ContextReport>>>,
    /// Session whose KV cache the context holds now (its saved KV on disk)
    memory_owner: Arc<Mutex<Option<String>>>,
    /// The loaded model's GPU use, to learn its peak from later requests (`cluaiz_plan::margin`)
    gpu_use: Arc<Mutex<Option<GpuUse>>>,
    /// Chat whose finished generation is in the context but not saved yet (`persist: false`)
    unsaved_chat: Arc<Mutex<Option<String>>>,
    /// Thinking tags of the loaded model per chat template (template -> tags); cleared on unload
    thinking_tags_cache: Arc<Mutex<Option<(Option<String>, ThinkingTags)>>>,
    /// Full plan banner of the last load (also written to the log)
    pub plan_report: Arc<Mutex<Option<String>>>,
    /// The loaded model's vocabulary for `count_tokens`, with the counts already made for it (text
    /// hash -> tokens; earlier messages come back every turn). Cleared under the write lock before
    /// the session is dropped, so no count runs on a freed model.
    vocab: Arc<std::sync::RwLock<Option<TokenCounter>>>,
    /// llama.cpp's description of the loaded model, read at load: a request's preflight reads it
    /// without waiting for a generation that holds the session (an MTP request alone holds it to its end)
    description: Arc<std::sync::RwLock<Option<ModelDescription>>>,
    /// The loaded model's chat template and its thinking tags, copied from its DNA at load, for the
    /// same reason (a generation holds the DNA lock to its end)
    template_tags: Arc<std::sync::RwLock<Option<(Option<String>, ThinkingTags)>>>,
    /// Text requests waiting for a slot of the shared steps (`batch_host`), and the gate for work that
    /// needs the model alone
    batch: Arc<llama_engine::native::batch::Queue>,
    /// Slots of the loaded model (`serving.slots` at its load); 1 when none is loaded
    slots: Arc<std::sync::atomic::AtomicU32>,
    /// The loaded model drafts with MTP
    mtp: Arc<std::sync::atomic::AtomicBool>,
}

/// Token counting for the loaded model
struct TokenCounter {
    vocab: llama_engine::native::VocabHandle,
    counted: std::sync::Mutex<std::collections::HashMap<u64, usize>>,
}

/// Counts kept per model; a long chat stays far below this
const MAX_COUNTED_TEXTS: usize = 4096;

type ThinkingTags = (Option<String>, Option<String>);

impl EngineHost {
    pub fn new() -> Self {
        llama_engine::route_llama_logs();
        unsafe {
            llama_engine::ffi::llama_cpp::llama_backend_init();
        }
        let model_transition = Arc::new(Mutex::new(()));
        let room = crate::media_room::MediaRoom::default();
        let onnx = crate::onnx_host::OnnxHost::with_transition(Arc::clone(&model_transition), room.clone());
        let embeddings = crate::embedding_host::EmbeddingHost::with_transition(Arc::clone(&model_transition), room.clone());
        let speech = crate::speech_host::SpeechHost::with_transition(Arc::clone(&model_transition), room.clone());
        room.register("ONNX", onnx.idle_releaser());
        room.register("speech", speech.idle_releaser());
        room.register("embedding", embeddings.idle_releaser());
        Self {
            media_admission: crate::media_admission::MediaAdmission::default(),
            onnx,
            embeddings,
            speech,
            room,
            current_plan: Arc::new(Mutex::new(None)),
            loaded_settings: Arc::new(Mutex::new(None)),
            active_session: Arc::new(Mutex::new(None)),
            model_transition,
            active_model_path: Arc::new(Mutex::new(None)),
            active_model_id: Arc::new(Mutex::new(None)),
            active_fingerprint: Arc::new(Mutex::new(None)),
            dna: Arc::new(Mutex::new(StructuralDNA::default())),
            last_prefilled_tokens: Arc::new(Mutex::new(Vec::new())),
            last_timings: Arc::new(Mutex::new(None)),
            last_thinking: Arc::new(Mutex::new(None)),
            last_context: Arc::new(Mutex::new(None)),
            memory_owner: Arc::new(Mutex::new(None)),
            gpu_use: Arc::new(Mutex::new(None)),
            unsaved_chat: Arc::new(Mutex::new(None)),
            thinking_tags_cache: Arc::new(Mutex::new(None)),
            plan_report: Arc::new(Mutex::new(None)),
            vocab: Arc::new(std::sync::RwLock::new(None)),
            description: Arc::new(std::sync::RwLock::new(None)),
            template_tags: Arc::new(std::sync::RwLock::new(None)),
            batch: Arc::new(Default::default()),
            slots: Arc::new(std::sync::atomic::AtomicU32::new(1)),
            mtp: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Token counts of `texts` with the loaded model's tokenizer, as parts of a prompt (special
    /// tokens parsed, no BOS). Does not wait for a running generation. None when no text model
    /// is loaded; the caller then estimates.
    pub fn count_tokens(&self, texts: &[&str]) -> Option<Vec<usize>> {
        use std::hash::{Hash, Hasher};
        let guard = self.vocab.read().unwrap_or_else(|e| e.into_inner());
        let counter = guard.as_ref()?;
        texts
            .iter()
            .map(|text| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                text.hash(&mut hasher);
                let key = hasher.finish();
                if let Some(&n) = counter.counted.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
                    return Some(n);
                }
                // SAFETY: the read lock keeps unload from freeing the model during the count.
                let n = unsafe { counter.vocab.count(text) }.ok()?;
                let mut counted = counter.counted.lock().unwrap_or_else(|e| e.into_inner());
                if counted.len() >= MAX_COUNTED_TEXTS {
                    counted.clear();
                }
                counted.insert(key, n);
                Some(n)
            })
            .collect()
    }

    /// Dynamically resolves thinking start and end markers directly from llama.cpp's native template engine
    /// Each lookup parses the whole template in llama.cpp, so the result is kept per template for the loaded model.
    pub async fn get_thinking_tags(&self, custom_tmpl: Option<&str>) -> ThinkingTags {
        // The fingerprint is set and cleared with the session, under its lock: "a model is loaded"
        // without waiting for a generation that holds the session
        if self.active_fingerprint.lock().await.is_some() {
            // Read once at load for the loaded model's template: reuse instead of re-parsing it per message
            if let Some((tmpl, tags)) = self.template_tags.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
                if tmpl.as_deref() == custom_tmpl {
                    return tags.clone();
                }
            }
            if let Some((tmpl, tags)) = self.thinking_tags_cache.lock().await.as_ref() {
                if tmpl.as_deref() == custom_tmpl {
                    return tags.clone();
                }
            }
        }
        let llama_guard = self.active_session.lock().await;
        let tags = match llama_guard.as_ref() {
            Some(session) => session.thinking_tags(custom_tmpl),
            None => extract_thinking_tags_native(std::ptr::null(), custom_tmpl),
        };
        if llama_guard.is_some() {
            *self.thinking_tags_cache.lock().await =
                Some((custom_tmpl.map(str::to_string), tags.clone()));
        }
        tags
    }

    /// Checks if a model at the specified path is currently resident in memory
    pub async fn is_model_loaded(&self, model_path: &str) -> bool {
        // The path is set and cleared with the session, under its lock (see `get_thinking_tags`)
        self.active_model_path.lock().await.as_deref() == Some(model_path)
    }

    /// Load key: model path + load-time settings (ctx setting, GPU layers, KV setting, FA, batch, mmap, buffer).
    /// It never includes live free memory, so a loaded model is not re-planned on the next message.
    /// The path part is the file's canonical form, so one file reached by two spellings (CEP `models.load`
    /// resolves it to `\\?\C:\...` on Windows, a chat request sends the registry's `C:\...`; a symlinked models
    /// folder on Linux) is one model and is not unloaded and loaded again (run 89).
    pub fn load_key(model_path: &str, settings: &ActiveUserSettings) -> String {
        format!(
            "{}|{}",
            same_file_key(model_path),
            settings.optimization.load_fingerprint()
        )
    }

    /// Checks if a model is resident matching the exact load parameters fingerprint
    pub async fn is_model_loaded_with_fingerprint(&self, fingerprint: &str) -> bool {
        // The fingerprint is set and cleared with the session, under its lock (see `get_thinking_tags`)
        self.active_fingerprint.lock().await.as_deref() == Some(fingerprint)
    }

    /// Single entry point for "make this model ready": the only place that plans + loads.
    /// `settings` = the user's settings, with a request's llama.cpp params already applied on top.
    /// - Same model and same load-time settings already resident -> returns the plan it was loaded with.
    /// - Otherwise: unload the old model first, then measure free memory, plan, and load.
    ///   (Planning before the unload would count the old model's VRAM as used and shrink the context.)
    pub async fn ensure_loaded(
        &self,
        model_id: &str,
        model_path: &std::path::Path,
        settings: &ActiveUserSettings,
    ) -> anyhow::Result<ExecutionPlan> {
        let _transition = self.model_transition.lock().await;
        let path_str = model_path.to_string_lossy().to_string();
        let key = Self::load_key(&path_str, settings);

        if self.is_model_loaded_with_fingerprint(&key).await {
            if let Some(plan) = self.current_plan.lock().await.clone() {
                self.learn_gpu_peak().await;
                return Ok(plan);
            }
        }

        self.unload_model_inner().await;
        crate::vram_use::load();
        let mut hw = crate::host::native_load::gguf_hardware();
        let geometry = cluaiz_models::GgufProber::probe_geometry(model_path)?;
        if !hw.gpus.is_empty() && settings.optimization.n_gpu_layers != Some(0) && cluaiz_plan::margin::correction(&geometry, settings).is_none() {
            learn_correction(&path_str, &geometry, &hw, settings);
        }
        let mut plan = Planner::create_plan(model_id, &geometry, &hw, settings);
        // The chat comes first on the GPU: when it would not run fully there, or Auto would give it
        // less than the context floor to stay there, idle models of the other kinds (speech,
        // transcription, embeddings) are freed and the chat is planned again on what that gave back.
        // A model serving a request right now is never freed.
        let floor = geometry.context_length.max(1).min(cluaiz_plan::AUTO_CONTEXT_FLOOR);
        let short_context = settings.optimization.context_setting() == cluaiz_core::ContextSetting::Auto && plan.context_window < floor;
        if !hw.gpus.is_empty()
            && settings.optimization.n_gpu_layers != Some(0)
            && (plan.selected_tier != cluaiz_plan::PlacementTier::GpuOnly || short_context)
        {
            let freed = self.room.free_others("chat");
            if !freed.is_empty() {
                hw = crate::host::native_load::gguf_hardware();
                let replanned = Planner::create_plan(model_id, &geometry, &hw, settings);
                tracing::info!(
                    "♻️ [EngineHost] Freed idle {} model(s) for the chat: {} -> {} blocks on the GPU, {} -> {} tokens",
                    freed.join(" + "), plan.block_split().0, replanned.block_split().0, plan.context_window, replanned.context_window
                );
                plan = replanned;
            }
        }
        if !plan.is_feasible() {
            // Still report why, so the user sees the numbers behind the refusal
            self.record_plan_report(plan.format_telemetry_banner(&geometry, &hw, settings))
                .await;
            load_history::append(load_history::Record {
                action: Some(load_history::Action::Load),
                outcome: Some(load_history::Outcome::Refused),
                cause: Some(load_history::Cause::Requested),
                model: model_id.to_string(),
                file: path_str.clone(),
                file_bytes: std::fs::metadata(model_path).ok().map(|m| m.len()),
                error: Some(plan.explanation.clone()),
                ..with_plan(load_history::Record::default(), &plan)
            });
            load_events::publish(LoadEvent {
                kind: Some(load_events::Kind::Refused),
                detail: Some(plan.explanation.clone()),
                ..event_with_plan(LoadEvent { model: model_id.to_string(), ..Default::default() }, &plan)
            });
            return Err(PlacementRefused(plan.explanation.clone()).into());
        }
        let measured_before = cluaiz_plan::margin::learned(&geometry, settings).is_some();
        let mut plan = self.load_model_inner(model_id, &path_str, &plan, settings, load_history::Cause::Requested).await?;
        // First load of this model here: it was planned with llama.cpp's fixed margin and has just
        // been measured. When the measurement allows a better placement on the same free memory,
        // that one is loaded. If it then leaves less than the desktop reserve free, its own (larger)
        // measurement is kept and the model is planned and loaded once more.
        if !measured_before && cluaiz_plan::margin::learned(&geometry, settings).is_some() {
            let better = Planner::create_plan(model_id, &geometry, &hw, settings);
            if better.is_feasible() && is_better_placement(&better, &plan) {
                tracing::info!(
                    "📏 [EngineHost] Measured on this GPU: reloading with {} blocks on the GPU and {} tokens (was {} and {})",
                    better.block_split().0, better.context_window, plan.block_split().0, plan.context_window
                );
                self.unload_model_inner().await;
                plan = self.load_model_inner(model_id, &path_str, &better, settings, load_history::Cause::Remeasured).await?;
            }
        }
        // A load that took more than planned steps down once to a smaller placement (`after_low_vram`)
        for _ in 0..2 {
            let free = cluaiz_hw::HardwareProber::with_live_memory().gpus.first().map_or(0.0, |g| g.vram_available_gb);
            match Planner::after_low_vram(&plan, &geometry, free, &hw, settings) {
                cluaiz_plan::StepDown::Keep => break,
                cluaiz_plan::StepDown::NoSmaller => {
                    tracing::warn!(
                        "⚠️ [EngineHost] Only {:.2} GB VRAM left after the load and no smaller placement to load",
                        free
                    );
                    break;
                }
                cluaiz_plan::StepDown::Smaller(safe) => {
                    tracing::warn!(
                        "⚠️ [EngineHost] Only {:.2} GB VRAM left after the load; loading {} blocks on the GPU and {} tokens ({:.2} GB planned, was {:.2})",
                        free, safe.block_split().0, safe.context_window, safe.vram_budget_gb, plan.vram_budget_gb
                    );
                    self.unload_model_inner().await;
                    plan = self.load_model_inner(model_id, &path_str, &safe, settings, load_history::Cause::StepDown).await?;
                }
            }
        }
        *self.current_plan.lock().await = Some(plan.clone());
        *self.loaded_settings.lock().await = Some(settings.clone());
        Ok(plan)
    }

    /// Plan this model would get right now, without loading it.
    /// Returns the loaded plan when the same model + settings is already resident.
    pub async fn preview_plan(
        &self,
        model_id: &str,
        model_path: &std::path::Path,
        settings: &ActiveUserSettings,
    ) -> anyhow::Result<ExecutionPlan> {
        let path_str = model_path.to_string_lossy().to_string();
        if self
            .is_model_loaded_with_fingerprint(&Self::load_key(&path_str, settings))
            .await
        {
            if let Some(plan) = self.current_plan.lock().await.clone() {
                return Ok(plan);
            }
        }
        crate::vram_use::load();
        let hw = crate::host::native_load::gguf_hardware();
        let geometry = cluaiz_models::GgufProber::probe_geometry(model_path)?;
        Ok(Planner::create_plan(model_id, &geometry, &hw, settings))
    }

    /// Plans and prepares model execution
    pub async fn prepare_model(
        &self,
        model_id: &str,
        geometry: &ModelGeometry,
        hardware: &SystemInfo,
        settings: &ActiveUserSettings,
    ) -> ExecutionPlan {
        let plan = Planner::create_plan(model_id, geometry, hardware, settings);
        let mut guard = self.current_plan.lock().await;
        *guard = Some(plan.clone());
        plan
    }

    /// Loads model into unified process memory using calculated ExecutionPlan.
    /// Returns the plan as loaded: if llama.cpp had to fall back (fewer GPU layers / CPU), the returned
    /// plan carries the real n_gpu_layers and says so, so the UI and API never show a placement that did not happen.
    pub async fn load_model(
        &self,
        model_path: &str,
        plan: &ExecutionPlan,
        settings: &ActiveUserSettings,
    ) -> anyhow::Result<ExecutionPlan> {
        let _transition = self.model_transition.lock().await;
        let model_id = std::path::Path::new(model_path)
            .parent()
            .and_then(|dir| dir.file_name())
            .map_or_else(|| model_path.to_string(), |name| name.to_string_lossy().into_owned());
        self.load_model_inner(&model_id, model_path, plan, settings, load_history::Cause::Requested).await
    }

    /// Loads, and writes the action to the load history (`load_history`) unless the model was
    /// resident already
    async fn load_model_inner(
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
    async fn load_model_attempts(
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
    async fn learn_gpu_peak(&self) {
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

    async fn record_plan_report(&self, banner: String) {
        tracing::info!("{}", banner);
        *self.plan_report.lock().await = Some(banner);
    }

    /// Safely unloads the active model from unified process memory
    pub async fn unload_model(&self) {
        let _transition = self.model_transition.lock().await;
        self.unload_model_inner().await;
    }

    async fn unload_model_inner(&self) {
        // Running shared-step requests finish first; none starts until the model is gone
        let _gate = self.exclusive().await;
        self.unload_model_alone().await;
        self.slots.store(1, std::sync::atomic::Ordering::Release);
        self.mtp.store(false, std::sync::atomic::Ordering::Release);
    }

    /// Waits until no shared-step request runs and keeps new ones out while the gate lives (`batch_host`)
    async fn exclusive(&self) -> Option<batch_host::Gate> {
        let shared = self.batch_shared();
        tokio::task::spawn_blocking(move || batch_host::Gate::take(shared)).await.ok()
    }

    fn batch_shared(&self) -> batch_host::Shared {
        batch_host::Shared {
            session: self.active_session.clone(),
            dna: self.dna.clone(),
            queue: self.batch.clone(),
            fingerprint: self.active_fingerprint.clone(),
            slots: self.slots.clone(),
        }
    }

    async fn unload_model_alone(&self) {
        let started = std::time::Instant::now();
        let mut llama_guard = self.active_session.lock().await;
        let was_loaded = llama_guard.is_some();
        // Counting stops before the model is freed (waits for a count already running)
        *self.vocab.write().unwrap_or_else(|e| e.into_inner()) = None;
        *self.description.write().unwrap_or_else(|e| e.into_inner()) = None;
        *self.template_tags.write().unwrap_or_else(|e| e.into_inner()) = None;
        *llama_guard = None;
        let model = self.active_model_id.lock().await.take();
        cluaiz_core::set_active_context(None);
        *self.current_plan.lock().await = None;
        *self.loaded_settings.lock().await = None;
        *self.thinking_tags_cache.lock().await = None;
        let mut path_guard = self.active_model_path.lock().await;
        let file = path_guard.take();
        let mut fp_guard = self.active_fingerprint.lock().await;
        *fp_guard = None;
        let mut tokens_guard = self.last_prefilled_tokens.lock().await;
        tokens_guard.clear();
        *self.memory_owner.lock().await = None;
        *self.gpu_use.lock().await = None;
        if !was_loaded {
            return;
        }
        let ms = started.elapsed().as_millis() as u64;
        tracing::info!("♻️ [EngineHost] Model unloaded from process memory ({ms} ms)");
        let model = model.unwrap_or_default();
        load_events::publish(LoadEvent { kind: Some(load_events::Kind::Unloaded), model: model.clone(), ms: Some(ms), ..Default::default() });
        load_history::append(load_history::Record {
            action: Some(load_history::Action::Unload),
            outcome: Some(load_history::Outcome::Ok),
            model,
            file: file.unwrap_or_default(),
            ms,
            ..Default::default()
        });
    }

    /// Dispatches prompt generation stream directly through static llama engine
    pub async fn dispatch_stream(&self, prompt: &str, max_tokens: usize) -> HostResponse {
        self.dispatch_request(
            GenerationRequest::Text {
                prompt: prompt.to_owned(),
                expected_key: None,
                media_lease: None,
                chat: None,
                persist: true,
            },
            max_tokens,
            None,
            None,
        )
        .await
    }

    /// API text requests retain their selected model identity and independent cancellation.
    /// With `persist_memory: false` the chat's KV is not saved after this step; the caller saves
    /// it once with `save_session_kv` when the turn ends.
    #[allow(clippy::too_many_arguments)]
    pub async fn dispatch_chat_text(
        &self,
        prompt: &str,
        max_tokens: usize,
        model_path: &std::path::Path,
        settings: &ActiveUserSettings,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        skip: Arc<std::sync::atomic::AtomicBool>,
        chat: Option<&str>,
        persist_memory: bool,
    ) -> HostResponse {
        self.dispatch_request(
            GenerationRequest::Text {
                prompt: prompt.to_owned(),
                expected_key: Some(Self::load_key(&model_path.to_string_lossy(), settings)),
                media_lease: None,
                chat: chat.map(str::to_owned),
                persist: persist_memory,
            },
            max_tokens,
            Some(cancel),
            Some(skip),
        )
        .await
    }

    async fn dispatch_request(
        &self,
        request: GenerationRequest,
        max_tokens: usize,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
        skip: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> HostResponse {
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
                return self.dispatch_shared(prompt, expected_key, media_lease, max_tokens, cancel, skip).await;
            }
            other => other,
        };
        let (tx, rx) = mpsc::channel::<String>(128);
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
                    let _ = tx.blocking_send(error_token(message));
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

                let tx_clone = tx.clone();
                llama.set_cancel_control(cancel.clone());
                let callback = Box::new(move |token: String| {
                    if cancel
                        .as_deref()
                        .unwrap_or(&cluaiz_core::GLOBAL_CANCEL_SIGNAL)
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        return false;
                    }
                    tx_clone.blocking_send(token).is_ok()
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
                        // Stored before the sender drops, so it is ready when the stream ends
                        *timings_arc.blocking_lock() = Some(llama.timings());
                        *thinking_arc.blocking_lock() = llama.thinking_report();
                        *context_arc.blocking_lock() = llama.context_report();
                    }
                    Err(e) => {
                        // A request refused for its size never touched the KV: its token list stays valid
                        if !e.is::<llama_engine::ContextExceeded>() {
                            tokens_guard.clear();
                        }
                        *timings_arc.blocking_lock() = None;
                        *thinking_arc.blocking_lock() = None;
                        *context_arc.blocking_lock() = None;
                        let _ = tx.blocking_send(error_token(e));
                    }
                }
                // The answer is complete for the client; then the chat's KV is saved for later turns
                // (now, or once at the end of the turn for a step with `persist: false`)
                drop(tx);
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
                let _ = tx.blocking_send(error_token("No model loaded in EngineHost"));
            }
            // The session lock goes before the gate opens for the scheduler
            drop(llama_guard);
        });

        HostResponse::TokenStream(rx)
    }

    /// A text request for the shared steps: checked like one that runs alone, then queued for a slot
    async fn dispatch_shared(
        &self,
        prompt: String,
        expected_key: Option<String>,
        media_lease: Option<crate::media_admission::MediaLease>,
        max_tokens: usize,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
        skip: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> HostResponse {
        let (tx, rx) = mpsc::channel::<String>(128);
        let cancel = cancel.unwrap_or_default();
        let changed = match &expected_key {
            Some(key) => self.active_fingerprint.lock().await.as_deref() != Some(key.as_str()),
            None => false,
        };
        if changed || cancel.load(std::sync::atomic::Ordering::Acquire) {
            let message = if changed { "Model/configuration changed before execution; retry" } else { "Request cancelled before execution" };
            let _ = tx.send(error_token(message)).await;
            return HostResponse::TokenStream(rx);
        }
        // The first slot's KV is the shared steps' now: the token list and saved-KV owner of a request
        // alone no longer describe it
        self.last_prefilled_tokens.lock().await.clear();
        *self.memory_owner.lock().await = None;
        let reports = batch_host::Reports { timings: self.last_timings.clone(), thinking: self.last_thinking.clone(), context: self.last_context.clone() };
        let keep = media_lease.map(|lease| Box::new(lease) as Box<dyn std::any::Any + Send>);
        let job = batch_host::text_job(prompt, expected_key, max_tokens, cancel, skip, tx, reports, keep);
        batch_host::submit(&self.batch_shared(), job);
        HostResponse::TokenStream(rx)
    }

    /// Saves `chat`'s KV once its turn has ended, when its last step was not saved and the context
    /// still holds it (another chat may have run since). Waits for a running generation.
    pub async fn save_session_kv(&self, chat: &str) {
        let llama_arc = self.active_session.clone();
        let path_arc = self.active_model_path.clone();
        let fingerprint_arc = self.active_fingerprint.clone();
        let tokens_arc = self.last_prefilled_tokens.clone();
        let owner_arc = self.memory_owner.clone();
        let unsaved_arc = self.unsaved_chat.clone();
        let plan_arc = self.current_plan.clone();
        let chat = chat.to_owned();
        let _ = tokio::task::spawn_blocking(move || {
            let llama_guard = llama_arc.blocking_lock();
            let Some(llama) = llama_guard.as_ref() else { return };
            let mut unsaved = unsaved_arc.blocking_lock();
            if unsaved.as_deref() != Some(chat.as_str()) || owner_arc.blocking_lock().as_deref() != Some(chat.as_str()) {
                return;
            }
            *unsaved = None;
            let memory = cluaiz_core::Settings::current().kv;
            if !memory.enabled {
                return;
            }
            let model_path = path_arc.blocking_lock().clone().unwrap_or_default();
            let memory_key = blocking_memory_key(&plan_arc, &fingerprint_arc, &model_path);
            let tokens = tokens_arc.blocking_lock();
            save_chat_kv(llama, &chat, &tokens, &memory_key, &model_path, &memory);
        })
        .await;
    }

    /// Nonblocking input evidence for planning; a busy or different model is unverified.
    pub fn input_support(
        &self,
        package: &cluaiz_models::capabilities::PackageCapabilities,
    ) -> crate::media_support::MediaSupportReport {
        use crate::media_support::{resolve_support, ValidatedPairing, CURRENT_NATIVE_CHAT_INPUTS};
        let (Ok(session), Ok(model)) = (
            self.active_session.try_lock(),
            self.active_model_path.try_lock(),
        ) else {
            return resolve_support(package, CURRENT_NATIVE_CHAT_INPUTS, None, &[]);
        };
        let mut inputs = CURRENT_NATIVE_CHAT_INPUTS.to_vec();
        let selected = model
            .as_deref()
            .and_then(|path| std::path::Path::new(path).canonicalize().ok())
            .is_some_and(|path| path == package.primary_file);
        if let Some(support) = session
            .as_ref()
            .filter(|_| selected)
            .and_then(NativeSession::projector_support)
        {
            inputs.retain(|input| match input {
                cluaiz_core::Modality::Image => support.vision,
                cluaiz_core::Modality::Audio => support.audio_sample_rate.is_some(),
                cluaiz_core::Modality::Text => true,
            });
        }
        let pairing = model
            .as_deref()
            .filter(|_| selected)
            .zip(session.as_ref().and_then(NativeSession::projector_path))
            .map(|(model, projector)| ValidatedPairing {
                model: std::path::Path::new(model),
                projector,
            });
        resolve_support(package, &inputs, pairing, &[])
    }

    /// Availability and attachment descriptors for existing general model endpoints.
    pub async fn media_support(
        &self,
        package: &cluaiz_models::capabilities::PackageCapabilities,
    ) -> crate::media_support::MediaSupportReport {
        use crate::media_support::AttachmentRoute;
        let mut report = self.input_support(package);
        let mut formats = cluaiz_media::formats::attachment_formats();
        formats.extend(cluaiz_media::formats::document_attachment_formats());
        let mut routes: Vec<_> = formats
            .iter()
            .map(|(input, format)| AttachmentRoute {
                input: *input,
                format,
            })
            .collect();
        let video_formats = tokio::task::spawn_blocking(cluaiz_media::video::attachment_formats)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        routes.extend(video_formats.iter().map(|format| AttachmentRoute {
            input: cluaiz_core::Modality::Image,
            format,
        }));
        report.set_attachment_routes(&routes);
        report
    }

    /// The next generation processes its whole prompt again instead of reusing the cached prefix
    /// (a speed test that measures prompt processing)
    pub async fn forget_prompt_cache(&self) {
        self.last_prefilled_tokens.lock().await.clear();
        *self.memory_owner.lock().await = None;
    }

    /// llama.cpp timings of the last finished generation (None before the first one)
    pub async fn last_timings(&self) -> Option<GenerationTimings> {
        *self.last_timings.lock().await
    }

    /// Thinking budget and use of the last finished generation (None when the model did not think)
    pub async fn last_thinking(&self) -> Option<ThinkingReport> {
        self.last_thinking.lock().await.clone()
    }

    /// What the context rules did in the last finished generation (prompt tokens, cache reuse,
    /// dropped turns, shifts, why it stopped)
    pub async fn last_context(&self) -> Option<ContextReport> {
        self.last_context.lock().await.clone()
    }

    /// llama.cpp's description of the loaded model (None when nothing is loaded)
    pub async fn model_description(&self) -> Option<ModelDescription> {
        self.description.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// llama-bench's measurement on the loaded model: `n_prompt` random tokens decoded in batches,
    /// then `n_gen` tokens one by one, `reps` times after one warmup. Returns nanoseconds per rep.
    /// The KV cache is cleared, so the next chat message prefills from scratch.
    pub async fn bench(
        &self,
        n_prompt: usize,
        n_gen: usize,
        reps: usize,
    ) -> anyhow::Result<Vec<u64>> {
        let llama_arc = self.active_session.clone();
        let tokens_arc = self.last_prefilled_tokens.clone();
        let owner_arc = self.memory_owner.clone();
        // The benchmark clears the whole KV: the shared-step requests finish first
        let gate = self.exclusive().await;
        let result = tokio::task::spawn_blocking(move || {
            let mut guard = llama_arc.blocking_lock();
            let llama = guard
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("No model loaded in EngineHost"))?;
            tokens_arc.blocking_lock().clear();
            *owner_arc.blocking_lock() = None;
            llama.bench(n_prompt, n_gen, reps)
        })
        .await;
        drop(gate);
        result?
    }
}

/// One spelling per file for the load key: the canonical path (symlinks resolved), without Windows' `\\?\`
/// prefix; the path as given when it cannot be resolved (a file that is gone keeps its old key).
fn same_file_key(model_path: &str) -> String {
    let resolved = std::fs::canonicalize(model_path)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| model_path.to_string());
    strip_verbatim(&resolved)
}

fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod same_file_key_tests {
    use super::*;

    #[test]
    fn verbatim_and_plain_spellings_of_one_file_get_one_key() {
        let dir = std::env::temp_dir().join(format!("cluaiz-load-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("model.gguf");
        std::fs::write(&file, b"x").unwrap();
        let plain = file.to_string_lossy().to_string();
        let canonical = std::fs::canonicalize(&file).unwrap().to_string_lossy().to_string();
        assert_eq!(same_file_key(&plain), same_file_key(&canonical));
        assert!(!same_file_key(&canonical).starts_with(r"\\?\"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verbatim_prefix_is_removed() {
        assert_eq!(strip_verbatim(r"\\?\C:\m\a.gguf"), r"C:\m\a.gguf");
        assert_eq!(strip_verbatim(r"\\?\UNC\srv\share\a.gguf"), r"\\srv\share\a.gguf");
        assert_eq!(strip_verbatim("/home/u/a.gguf"), "/home/u/a.gguf");
    }

    #[test]
    fn a_missing_file_keeps_the_path_as_given() {
        assert_eq!(same_file_key("/no/such/dir/a.gguf"), "/no/such/dir/a.gguf");
    }
}

/// Once per model and settings: llama.cpp's dry run of the model fully on the GPU (no allocation)
/// against the planner's estimate of the same placement; the planner corrects its estimate by the
/// difference from then on (`cluaiz_plan::margin::correction`)
fn learn_correction(model_path: &str, geometry: &ModelGeometry, hw: &SystemInfo, settings: &ActiveUserSettings) {
    let ubatch = settings.optimization.resolved_ubatch_size();
    let kv = cluaiz_core::KvCacheQuantization::Kv8;
    let n_ctx = geometry.context_length.max(1).min(cluaiz_plan::AUTO_CONTEXT_FLOOR);
    let placement = native_load::Placement {
        n_gpu_layers: -1,
        n_cpu_moe: 0,
        use_mmap: true,
        disk_stream: false,
        n_ctx,
        kv,
        kv_offload: true,
        op_offload: true,
        moe_cache_bytes: 0,
        moe_cache_cpu_share: 0.0,
    };
    let started = std::time::Instant::now();
    match native_load::project(model_path, &placement, settings, hw) {
        Ok(projected) if projected.gpu.total() > 0 => {
            let estimate = geometry.weights.full_gpu() + geometry.kv_cache_bytes(n_ctx, kv, ubatch) + geometry.logits_buffer_bytes(ubatch);
            let gib = cluaiz_core::bytes_to_gib;
            let correction = gib(projected.gpu.total()) - gib(estimate);
            tracing::info!(
                "📐 [EngineHost] llama.cpp dry run, full GPU at {} tokens: model {:.2} + context {:.2} + compute {:.2} = {:.2} GB vs estimate {:.2} GB ({:+.2}) in {} ms",
                n_ctx, gib(projected.gpu.model), gib(projected.gpu.context), gib(projected.gpu.compute),
                gib(projected.gpu.total()), gib(estimate), correction, started.elapsed().as_millis()
            );
            cluaiz_plan::margin::record_correction(geometry, settings, correction);
            crate::vram_use::save();
        }
        Ok(_) => tracing::info!("📐 [EngineHost] llama.cpp dry run placed nothing on a GPU; the estimate is kept"),
        Err(e) => tracing::warn!("⚠️ [EngineHost] llama.cpp dry run failed ({}); the estimate is kept", e),
    }
}

/// What the loaded model was planned to take on the GPU and how much was free before it loaded
#[derive(Clone)]
struct GpuUse {
    key: String,
    free_before_gb: f64,
    planned_gb: f64,
}

/// llama.cpp loads one request may make: the planned placement and two smaller ones
const MAX_LOAD_ATTEMPTS: u8 = 3;

/// What a load did besides the plan it returns, for the load history
#[derive(Default)]
struct LoadFacts {
    /// llama.cpp loads made: 0 when the model was resident already
    attempts: u8,
    /// Why the first attempt failed, when a retry followed
    first_error: Option<String>,
    /// VRAM the load took, when it could be measured
    vram_taken_gb: Option<f64>,
}

/// `record` with the placement of `plan`
fn with_plan(record: load_history::Record, plan: &ExecutionPlan) -> load_history::Record {
    load_history::Record {
        placement: Some(format!("{:?}", plan.selected_tier)),
        n_gpu_layers: Some(plan.n_gpu_layers),
        n_cpu_moe: Some(plan.n_cpu_moe),
        n_ctx: Some(plan.context_window),
        vram_planned_gb: Some((plan.vram_budget_gb * 100.0).round() / 100.0),
        ..record
    }
}

/// `event` with the placement of `plan`
fn event_with_plan(event: LoadEvent, plan: &ExecutionPlan) -> LoadEvent {
    LoadEvent {
        placement: Some(format!("{:?}", plan.selected_tier)),
        n_gpu_layers: Some(plan.n_gpu_layers),
        n_cpu_moe: Some(plan.n_cpu_moe),
        n_ctx: Some(plan.context_window),
        vram_planned_gb: Some((plan.vram_budget_gb * 100.0).round() / 100.0),
        ..event
    }
}

/// `GpuOnly, -1 GPU layers, n_cpu_moe 0, 16384 tokens`
fn placement_line(plan: &ExecutionPlan) -> String {
    format!("{:?}, {} GPU layers, n_cpu_moe {}, {} tokens", plan.selected_tier, plan.n_gpu_layers, plan.n_cpu_moe, plan.context_window)
}

/// Runs a llama.cpp load with its steps published as load events
fn observed_load<T>(model_id: &str, attempt: u8, load: impl FnOnce() -> T) -> T {
    let run = || {
        let model = model_id.to_string();
        llama_engine::native::load_steps::observe(
            move |step| load_events::publish(load_events::of_step(&model, attempt, step)),
            load,
        )
    };
    // Keep the load and its guards in this call. On the daemon runtime, let Tokio
    // hand off the worker so CEP can forward notices while llama.cpp is loading.
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(run)
    } else {
        run()
    }
}

/// Whether `candidate` runs more of the model on the GPU than `current`, or as much with a bigger
/// context
fn is_better_placement(candidate: &ExecutionPlan, current: &ExecutionPlan) -> bool {
    let (gpu_new, gpu_now) = (candidate.block_split().0, current.block_split().0);
    gpu_new > gpu_now || (gpu_new == gpu_now && candidate.context_window > current.context_window)
}

/// The identity a saved chat KV must match for the loaded model (see `session_kv::memory_key`)
fn blocking_memory_key(
    plan: &Mutex<Option<ExecutionPlan>>,
    fingerprint: &Mutex<Option<String>>,
    model_path: &str,
) -> String {
    let kv_type = plan
        .blocking_lock()
        .as_ref()
        .map(|p| format!("{:?}", p.kv_cache_type))
        .unwrap_or_default();
    crate::session_kv::memory_key(fingerprint.blocking_lock().as_deref().unwrap_or_default(), model_path, &kv_type)
}

/// Writes the chat's KV to disk and logs the result
fn save_chat_kv(
    llama: &NativeSession,
    chat: &str,
    tokens: &[i32],
    memory_key: &str,
    model_path: &str,
    memory: &cluaiz_core::SessionKvSettings,
) {
    let started = std::time::Instant::now();
    let positions = llama.context_report().map_or(tokens.len(), |r| r.n_tokens);
    match crate::session_kv::save(llama, chat, tokens, positions, memory_key, model_path, memory) {
        Ok(bytes) => tracing::info!(
            "💾 [SessionKv] Saved the KV of session {} ({:.1} MB) in {} ms",
            chat,
            bytes as f64 / 1_048_576.0,
            started.elapsed().as_millis()
        ),
        Err(e) => tracing::warn!("💾 [SessionKv] Could not save the KV of session {}: {}", chat, e),
    }
}
