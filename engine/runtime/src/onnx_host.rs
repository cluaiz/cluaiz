//! Serialized ONNX task lifecycle, typed results and request-specific retention.
use anyhow::{bail, Context, Result};
use cluaiz_core::ActiveUserSettings;
use cluaiz_models::{
    capabilities::PackageCapabilities, prober::OnnxProber, types::manifest::ModelRegistryEntry,
};
pub use onnx_engine::media::{AudioInput, AudioOutput, AudioTask, Growing, SttOptions, SttPass};
pub use onnx_engine::audio::tts::{WordTime, WordTimes};
pub use onnx_engine::audio::tts::is_experimental_family;
pub use onnx_engine::text::{EmbeddingInput, EmbeddingOutput};
use onnx_engine::OnnxEngine;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct OnnxModel {
    pub id: String,
    dir: PathBuf,
    primary: PathBuf,
    graphs: Vec<PathBuf>,
    asset_key: String,
    entry: ModelRegistryEntry,
}

impl OnnxModel {
    pub fn tts_capabilities(&self) -> Result<onnx_engine::audio::tts::capabilities::TtsCapabilities> {
        onnx_engine::audio::tts::capabilities::discover(&self.dir)
    }
    /// The package's TTS voices (empty for a single-voice model).
    pub fn voices(&self) -> Vec<onnx_engine::audio::tts::languages::Voice> {
        onnx_engine::audio::tts::languages::list_voices(&self.dir)
    }

    /// The languages this speech-to-text package can transcribe (empty for a one-language model).
    pub fn stt_languages(&self) -> Vec<String> {
        onnx_engine::audio::stt::families::stt_languages(&self.dir)
    }

    /// Resolve declared assets inside the selected installed package only.
    pub fn from_registry(entry: &ModelRegistryEntry, task: AudioTask) -> Result<Self> {
        if !entry
            .supported_tasks
            .iter()
            .any(|t| AudioTask::parse(t).ok() == Some(task))
        {
            bail!("Selected model does not declare task {}", task.as_str());
        }
        Self::from_package(entry)
    }

    /// Validate an explicit package; graph signatures remain authoritative at load.
    pub fn from_package(entry: &ModelRegistryEntry) -> Result<Self> {
        if !entry.format_type.eq_ignore_ascii_case("onnx") {
            bail!("This ONNX task owner requires an ONNX package");
        }
        let dir = std::fs::canonicalize(&entry.local_dir)?;
        let primary = entry
            .files
            .iter()
            .find(|f| f.is_primary)
            .context("ONNX package requires an explicit primary graph")?;
        let primary = std::fs::canonicalize(dir.join(&primary.name))?;
        let mut graphs = Vec::new();
        let mut stamps = Vec::new();
        for file in &entry.files {
            let path = std::fs::canonicalize(dir.join(&file.name))?;
            if !path.starts_with(&dir) || !path.is_file() {
                bail!("Declared asset is outside the model package or not a file");
            }
            let meta = std::fs::metadata(&path)?;
            stamps.push((
                file.name.clone(),
                meta.len(),
                meta.modified()?
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos(),
            ));
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
            {
                graphs.push(path);
            }
        }
        if !graphs.contains(&primary) {
            bail!("Primary asset is not a declared ONNX graph");
        }
        let snapshot = PackageCapabilities::asset_snapshot(&dir);
        let missing = missing_assets(&primary, &snapshot)?;
        if !missing.is_empty() {
            bail!(
                "Required ONNX helper assets are missing: {}",
                missing.join(", ")
            );
        }
        graphs.sort_by_key(|p| (p != &primary, p.clone()));
        stamps.sort_by(|a, b| a.0.cmp(&b.0));
        let asset_key = serde_json::to_string(&(entry, stamps, snapshot))?;
        Ok(Self {
            id: entry.id.clone(),
            dir,
            primary,
            graphs,
            asset_key,
            entry: entry.clone(),
        })
    }
}

/// The package's missing helper assets. Reading every graph's signature takes a noticeable part
/// of a second for large models and every request validates its package, so the answer is kept
/// for as long as the package's files (names, sizes, times) stay the same.
fn missing_assets(
    primary: &std::path::Path,
    snapshot: &[cluaiz_models::capabilities::PackageAssetStamp],
) -> Result<Vec<String>> {
    static KNOWN: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());
    let key = format!("{}|{}", primary.display(), serde_json::to_string(snapshot)?);
    if let Some(missing) = KNOWN
        .lock()
        .ok()
        .and_then(|known| known.iter().find(|(k, _)| *k == key).map(|(_, m)| m.clone()))
    {
        return Ok(missing);
    }
    let missing = PackageCapabilities::inspect(primary)?.missing_onnx_assets();
    if let Ok(mut known) = KNOWN.lock() {
        known.retain(|(k, _)| !k.starts_with(&format!("{}|", primary.display())));
        known.push((key, missing.clone()));
    }
    Ok(missing)
}

/// Speech-to-text runs the encoder, the uncached decoder and (when packaged) the decoder that
/// continues from cached keys/values. A merged decoder (`use_cache_branch`) repeats both and is
/// not loaded, so it takes no GPU memory or load time. Signatures are read without the weights;
/// an unreadable graph is kept.
fn stt_graphs(graphs: &[PathBuf]) -> Vec<PathBuf> {
    graphs
        .iter()
        .filter(|path| {
            OnnxProber::read_signature(path).map_or(true, |signature| {
                !signature.inputs.iter().any(|input| input.name == "use_cache_branch")
            })
        })
        .cloned()
        .collect()
}

#[derive(Debug)]
pub enum AudioEvent {
    Chunk(String),
    Completed(AudioOutput),
}

struct Resident {
    key: String,
    task: String,
    id: String,
    generation: u64,
    engine: OnnxEngine,
    package_key: String,
    readiness: Option<crate::media_support::ValidatedOnnxTask>,
    provider_settings_key: String,
    /// Set when the package was put on the CPU only because the GPU had no room for it (its
    /// measurement key): it moves back to the GPU once there is room
    cpu_for_room: Option<String>,
}

#[derive(Default)]
struct AudioState {
    resident: Option<Resident>,
    /// Models of the other tasks, kept loaded beside the active one (at most one per task), so a
    /// voice turn (transcribe, then speak) does not reload both every time
    parked: Vec<Resident>,
    generation: u64,
}

/// One native audio request executes at a time; mutex guards never cross await.
#[derive(Clone, Default)]
pub struct OnnxHost {
    state: Arc<Mutex<AudioState>>,
    /// Requests that wait for `state`
    waiting: Arc<AtomicUsize>,
    transition: Arc<tokio::sync::Mutex<()>>,
    room: crate::media_room::MediaRoom,
}

struct AudioExecution {
    model: OnnxModel,
    task: AudioTask,
    input: AudioInput,
    options: SttOptions,
    settings: ActiveUserSettings,
    keep_alive: Option<i32>,
}

struct OnnxLease<'a> {
    model: &'a OnnxModel,
    task: &'a str,
    settings: &'a ActiveUserSettings,
    keep_alive: Option<i32>,
    handle: &'a tokio::runtime::Handle,
    retry_blocked: Option<&'a dyn Fn() -> bool>,
}

/// Shared additive admission for the complete TTS package, rather than each graph independently.
fn tts_load_settings(model: &OnnxModel, task: &str, settings: &ActiveUserSettings) -> Result<cluaiz_core::OnnxSettings> {
    let mut effective = settings.onnx.clone();
    if task != "text_to_speech" { return Ok(effective); }
    let package = PackageCapabilities::inspect(&model.primary)?;
    let weights_bytes = graph_asset_bytes(&model.dir, &package.onnx_graphs)?;
    let needs = cluaiz_plan::media_budget::MediaRequirements {
        weights_bytes, workspace_bytes: settings.media.projector_workspace_bytes.get(), decoded_bytes: 0,
    };
    let budget = cluaiz_plan::media_budget::MediaBudget::plan(needs,
        &cluaiz_hw::HardwareProber::with_live_memory(), settings, effective.n_gpu_layers != 0)?;
    if budget.placement() == cluaiz_plan::media_budget::ProjectorPlacement::Cpu {
        if effective.n_gpu_layers > 0 { bail!("Requested ONNX speech GPU placement exceeds the current shared memory budget"); }
        effective.n_gpu_layers = 0;
    }
    tracing::info!(model = %model.id, gpu = effective.n_gpu_layers != 0, host_estimate_bytes = budget.host_bytes(),
        device_estimate_bytes = budget.device_bytes(), "TTS package load admission (estimates, not a reservation)");
    Ok(effective)
}

/// The device an ONNX package loads on. Once it was measured on this GPU it goes there only when
/// what it took then fits in the free VRAM beside whatever is loaded (the chat model first), with
/// the desktop reserve left; otherwise it runs on the CPU. Never measured: the speech admission
/// estimate and the engine's own check decide, and this load is measured.
fn onnx_load_settings(model: &OnnxModel, task: &str, settings: &ActiveUserSettings) -> Result<(cluaiz_core::OnnxSettings, String, bool)> {
    crate::vram_use::load();
    let key = device_key(&model.id, task);
    let mut effective = settings.onnx.clone();
    // A package whose run failed on this GPU before goes to the CPU directly (Auto only), instead
    // of loading on the GPU, failing and loading again
    if effective.n_gpu_layers < 0 && cluaiz_plan::margin::learned_key(&format!("{key}:gpu_failed")).is_some() {
        effective.n_gpu_layers = 0;
        tracing::info!(model = %model.id, task, "ONNX on the CPU: its run failed on this GPU before");
        return Ok((effective, key, false));
    }
    if effective.n_gpu_layers != 0 {
        if let Some(need) = cluaiz_plan::margin::learned_key(&key) {
            let hw = cluaiz_hw::HardwareProber::with_live_memory();
            let free = hw.gpus.first().map_or(0.0, |g| g.vram_available_gb);
            let reserve = cluaiz_plan::margin::reserve_gb(&hw);
            let for_room = need + reserve > free && effective.n_gpu_layers < 0;
            if for_room {
                effective.n_gpu_layers = 0;
                tracing::info!(model = %model.id, task, "ONNX on the CPU: it took {:.2} GB on the GPU, {:.2} GB is free with {:.2} GB kept back", need, free, reserve);
            } else {
                tracing::info!(model = %model.id, task, "ONNX on the GPU: it took {:.2} GB there, {:.2} GB is free", need, free);
            }
            return Ok((effective, key, for_room));
        }
    }
    Ok((tts_load_settings(model, task, settings)?, key, false))
}

/// What an ONNX package's GPU measurements are kept under. They hold for the GPU runtime they were
/// taken with: with the CUDA + cuDNN runtime installed later, a package that failed or was measured
/// on DirectML is tried and measured again on CUDA
fn device_key(model_id: &str, task: &str) -> String {
    let drivers = onnx_engine::cudnn_driver::default_drivers_dir();
    let runtime = if onnx_engine::cudnn_driver::is_cuda_runtime_available_in(&drivers) { "cuda" } else { "other" };
    format!("onnx:{model_id}:{task}:{runtime}")
}

/// Whether a package measured at `key` now fits on the GPU with the desktop reserve left
fn fits_on_gpu_now(key: &str) -> bool {
    let Some(need) = cluaiz_plan::margin::learned_key(key) else { return false };
    let hw = cluaiz_hw::HardwareProber::with_live_memory();
    let free = hw.gpus.first().map_or(0.0, |g| g.vram_available_gb);
    need + cluaiz_plan::margin::reserve_gb(&hw) <= free
}

/// Records what an ONNX package took on the GPU since `before_gb` was free (the largest seen is
/// kept). When it left less than the desktop reserve free, Windows may have put the rest in shared
/// memory and the drop in free VRAM is less than it took: it needed at least all that was free.
/// True when it filled the GPU.
fn record_device_use(key: &str, before_gb: f64) -> bool {
    let hw = cluaiz_hw::HardwareProber::with_live_memory();
    let after = hw.gpus.first().map_or(0.0, |g| g.vram_available_gb);
    let filled = after < cluaiz_plan::margin::reserve_gb(&hw);
    let taken_gb = if filled { before_gb } else { before_gb - after };
    if taken_gb > 0.01 && cluaiz_plan::margin::record_key(key, taken_gb) {
        if filled {
            tracing::info!("📏 [ONNX] {} filled the GPU ({:.2} GB free after it); kept as needing at least {:.2} GB", key, after, taken_gb);
        } else {
            tracing::info!("📏 [ONNX] {} takes {:.2} GB on the GPU", key, taken_gb);
        }
        crate::vram_use::save();
    }
    filled
}

fn free_idle(state: &Mutex<AudioState>) -> bool {
    let Ok(mut state) = state.try_lock() else { return false };
    let parked = !state.parked.is_empty();
    state.parked.clear();
    state.resident.take().is_some() || parked
}

fn graph_asset_bytes(dir: &std::path::Path, graphs: &[cluaiz_models::prober::OnnxProbeResult]) -> Result<u64> {
    let mut paths = std::collections::BTreeSet::new();
    for graph in graphs {
        let graph_path = dir.join(&graph.file).canonicalize()?;
        let parent = graph_path.parent().context("Graph parent missing")?;
        paths.insert(graph_path.clone());
        for file in &graph.external_files { paths.insert(parent.join(file).canonicalize()?); }
    }
    paths.iter().try_fold(0_u64, |total, path| -> Result<u64> {
        if !path.starts_with(dir) { bail!("TTS graph weights escape the selected package"); }
        total.checked_add(std::fs::metadata(path)?.len()).context("TTS package size overflow")
    })
}

impl OnnxHost {
    pub(crate) fn with_transition(transition: Arc<tokio::sync::Mutex<()>>, room: crate::media_room::MediaRoom) -> Self {
        Self { transition, room, ..Default::default() }
    }

    /// Frees the resident ONNX model (speech, transcription, embedding) when no request is using
    /// it; true when one was freed
    pub fn unload_idle(&self) -> bool {
        free_idle(&self.state)
    }

    /// [`Self::unload_idle`] for another owner, without keeping this one alive
    pub(crate) fn idle_releaser(&self) -> impl Fn() -> bool + Send + Sync + 'static {
        let state = Arc::downgrade(&self.state);
        move || state.upgrade().is_some_and(|state| free_idle(&state))
    }

    /// Whether a request waits for the model at work. Work that can be left out gives way to it
    pub fn is_waited_for(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) > 0
    }

    /// Release only an inactive ONNX TTS resident when the GGUF speech backend is selected.
    pub fn unload_tts(&self) -> Result<bool> {
        let mut state = self.state.lock().map_err(|_| anyhow::anyhow!("ONNX owner mutex poisoned"))?;
        let parked = state.parked.len();
        state.parked.retain(|r| r.task != "text_to_speech");
        let freed_parked = state.parked.len() != parked;
        if !state.resident.as_ref().is_some_and(|r| r.task == "text_to_speech") { return Ok(freed_parked); }
        state.resident = None;
        Ok(true)
    }

    pub fn dispatch(
        &self,
        model: OnnxModel,
        task: AudioTask,
        input: AudioInput,
        options: SttOptions,
        settings: ActiveUserSettings,
        keep_alive: Option<i32>,
        admission: Option<crate::media_admission::MediaLease>,
    ) -> mpsc::Receiver<Result<AudioEvent, String>> {
        let (tx, rx) = mpsc::channel(8);
        let owner = self.clone();
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _admission = admission;
            let result = owner.execute(
                AudioExecution {
                    model,
                    task,
                    input,
                    options,
                    settings,
                    keep_alive,
                },
                &tx,
                &handle,
            );
            if let Err(error) = result {
                let _ = tx.blocking_send(Err(format!("{error:#}")));
            }
        });
        rx
    }

    fn execute(
        &self,
        request: AudioExecution,
        tx: &mpsc::Sender<Result<AudioEvent, String>>,
        handle: &tokio::runtime::Handle,
    ) -> Result<()> {
        let AudioExecution {
            model,
            task,
            input,
            options,
            settings,
            keep_alive,
        } = request;
        if tx.is_closed() {
            bail!("Audio output consumer stopped before execution");
        }
        let output_started = std::sync::atomic::AtomicBool::new(false);
        let mut emit = |chunk| {
            output_started.store(true, std::sync::atomic::Ordering::Relaxed);
            tx.blocking_send(Ok(AudioEvent::Chunk(chunk))).is_ok()
        };
        let retry_blocked = || output_started.load(std::sync::atomic::Ordering::Relaxed) || tx.is_closed();
        let output = self.with_engine(
            OnnxLease {
                model: &model,
                task: task.as_str(),
                settings: &settings,
                keep_alive,
                handle,
                retry_blocked: Some(&retry_blocked),
            },
            |engine| {
                let graphs = match task {
                    AudioTask::TextToSpeech => model.graphs.clone(),
                    _ => stt_graphs(&model.graphs),
                };
                engine.load_audio_package(&model.dir, &model.primary, &graphs, task)
            },
            |engine| {
                engine.execute_prepared_audio(
                    task,
                    &input,
                    &options,
                    settings.media.limits,
                    Some(&mut emit),
                )
            },
        )?;
        tx.blocking_send(Ok(AudioEvent::Completed(output)))
            .map_err(|_| anyhow::anyhow!("Audio output consumer stopped"))?;
        Ok(())
    }

    /// Text batches and prepared images reuse the same native lease owner.
    pub async fn embed(
        &self,
        model: OnnxModel,
        inputs: Vec<onnx_engine::text::EmbeddingInput>,
        settings: ActiveUserSettings,
        keep_alive: Option<i32>,
    ) -> Result<Vec<onnx_engine::text::EmbeddingOutput>> {
        self.embed_inputs(model, inputs, settings, keep_alive, false).await?.into_iter().collect()
    }

    /// [`Self::embed`] where an input that fails is an error in its own place, without holding back
    /// the others
    pub async fn embed_each(
        &self,
        model: OnnxModel,
        inputs: Vec<onnx_engine::text::EmbeddingInput>,
        settings: ActiveUserSettings,
    ) -> Result<Vec<Result<onnx_engine::text::EmbeddingOutput>>> {
        self.embed_inputs(model, inputs, settings, None, true).await
    }

    async fn embed_inputs(
        &self,
        model: OnnxModel,
        inputs: Vec<onnx_engine::text::EmbeddingInput>,
        settings: ActiveUserSettings,
        keep_alive: Option<i32>,
        each: bool,
    ) -> Result<Vec<Result<onnx_engine::text::EmbeddingOutput>>> {
        let owner = self.clone();
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            owner.with_engine(
                OnnxLease {
                    model: &model,
                    task: "embedding",
                    settings: &settings,
                    keep_alive,
                    handle: &handle,
                    retry_blocked: None,
                },
                |engine| engine.load_embedding_package(&model.dir, &model.primary),
                |engine| {
                    let mut outputs = Vec::new();
                    let mut bytes = 0u64;
                    for input in &inputs {
                        let output = match engine.execute_embedding(input, settings.media.limits) {
                            Ok(output) => output,
                            Err(error) if each => {
                                outputs.push(Err(error));
                                continue;
                            }
                            Err(error) => return Err(error),
                        };
                        bytes = (output.vector.len() as u64)
                            .checked_mul(4)
                            .and_then(|size| bytes.checked_add(size))
                            .context("Embedding batch output size overflow")?;
                        settings.media.limits.check_decoded_bytes(bytes)?;
                        outputs.push(Ok(output));
                    }
                    Ok(outputs)
                },
            )
        })
        .await?
    }

    fn with_engine<T>(
        &self,
        lease: OnnxLease<'_>,
        load: impl Fn(&mut OnnxEngine) -> Result<()>,
        mut execute: impl FnMut(&OnnxEngine) -> Result<T>,
    ) -> Result<T> {
        let OnnxLease {
            model,
            task,
            settings,
            keep_alive,
            handle,
            retry_blocked,
        } = lease;
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let state = self.state.lock();
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        let mut state = state.map_err(|_| anyhow::anyhow!("ONNX owner mutex poisoned"))?;
        if OnnxModel::from_package(&model.entry)?.asset_key != model.asset_key {
            bail!("Selected ONNX package changed while queued; retry with current assets");
        }
        let key = serde_json::to_string(&(&model.asset_key, task, &settings.onnx))?;
        state.generation = state
            .generation
            .checked_add(1)
            .context("ONNX request generation overflow")?;
        let generation = state.generation;
        // Another task's model steps aside but stays loaded (one per task); a model of this task
        // that is not the one asked for is freed; a parked model for this request comes back
        if state.resident.as_ref().is_some_and(|r| r.key != key) {
            if let Some(previous) = state.resident.take() {
                if previous.task != task {
                    state.parked.retain(|r| r.task != previous.task);
                    state.parked.push(previous);
                }
            }
        }
        state.parked.retain(|r| r.task != task || r.key == key);
        if state.resident.is_none() {
            if let Some(i) = state.parked.iter().position(|r| r.key == key) {
                state.resident = Some(state.parked.remove(i));
            }
        }
        // A package put on the CPU for lack of room goes back to the GPU once there is room
        if state.resident.as_ref().and_then(|r| r.cpu_for_room.as_deref()).is_some_and(fits_on_gpu_now) {
            tracing::info!(model = %model.id, task, "ONNX back to the GPU: there is room for it now");
            state.resident = None;
        }
        // Free VRAM before a fresh GPU load, to measure what the package takes
        let mut measuring: Option<(String, f64)> = None;
        let mut cpu_for_room = None;
        if state.resident.as_ref().is_none_or(|r| r.key != key) {
            state.resident = None; // Free the previous graph before allocating its replacement.
            let _transition = self.transition.blocking_lock();
            let (effective, measure_key, for_room) =
                self.room.retry_freeing_others("ONNX", || onnx_load_settings(model, task, settings))?;
            if for_room {
                cpu_for_room = Some(measure_key.clone());
            }
            if effective.n_gpu_layers != 0 {
                measuring = Some((measure_key, crate::vram_use::free_gb()));
            }
            let mut engine = OnnxEngine::with_settings(effective.clone())?;
            if let Err(error) = load(&mut engine) {
                // Models kept for other tasks, or idle models of other kinds, may be what left too
                // little memory: free them, once
                let parked = !state.parked.is_empty();
                state.parked.clear();
                let freed = self.room.free_others("ONNX");
                if !parked && freed.is_empty() {
                    return Err(error);
                }
                tracing::warn!(model = %model.id, task, %error, ?freed, "ONNX load failed with other models kept; freeing them and loading again");
                engine = OnnxEngine::with_settings(effective.clone())?;
                load(&mut engine)?;
            }
            if let Some((measure_key, before)) = measuring.clone() {
                if record_device_use(&measure_key, before) && settings.onnx.n_gpu_layers < 0 {
                    // It did not fit beside what is loaded, and spilled it runs slower than on the
                    // CPU: it goes to the CPU now and back to the GPU when there is room
                    tracing::info!(model = %model.id, task, "ONNX on the CPU: it filled the GPU");
                    drop(engine);
                    let mut cpu = effective;
                    cpu.n_gpu_layers = 0;
                    engine = OnnxEngine::with_settings(cpu)?;
                    load(&mut engine)?;
                    cpu_for_room = Some(measure_key);
                    measuring = None;
                }
            }
            state.resident = Some(Resident {
                key: key.clone(),
                task: task.to_owned(),
                id: model.id.clone(),
                generation,
                engine,
                package_key: model.asset_key.clone(),
                readiness: None,
                provider_settings_key: serde_json::to_string(&settings.onnx)?,
                cpu_for_room,
            });
        }
        let resident = state
            .resident
            .as_mut()
            .context("ONNX session was not published")?;
        resident.generation = generation;
        if task == "text_to_speech" {
            // A load can take more RAM than its estimate and leave too little for the request
            if let Err(error) = self.room.retry_freeing_others("ONNX", || cluaiz_plan::media_budget::check_request_ram(
                settings.media.projector_workspace_bytes.get(), 0, &cluaiz_hw::HardwareProber::with_live_memory(), settings)) {
                state.resident = None;
                return Err(error);
            }
        }
        let resident = state.resident.as_mut().context("ONNX session was not published")?;
        let mut result = execute(&resident.engine);
        // The first run grows the session's GPU arena: measure again. If that filled the GPU, the
        // next request loads it where the measurement says (the CPU, unless there is room)
        let filled = measuring.as_ref().is_some_and(|(key, before)| record_device_use(key, *before))
            && settings.onnx.n_gpu_layers < 0;
        // Never restart speech after a part was emitted or its consumer disconnected.
        if task == "text_to_speech"
            && result
                .as_ref()
                .err()
                .is_some_and(|error| resident.engine.permits_cpu_execution_retry(error, retry_blocked.is_some_and(|blocked| blocked())))
        {
            let provider_error = result
                .as_ref()
                .err()
                .map(|error| format!("{error:#}"))
                .unwrap_or_default();
            tracing::warn!(model = %model.id, error = %provider_error, "TTS GPU execution failed; releasing session before CPU retry");
            if cluaiz_plan::margin::record_key(&format!("{}:gpu_failed", device_key(&model.id, task)), 1.0) {
                crate::vram_use::save();
            }
            state.resident = None;
            let engine = {
                let _transition = self.transition.blocking_lock();
                let mut cpu_request = settings.clone();
                cpu_request.onnx.n_gpu_layers = 0;
                let cpu_settings = tts_load_settings(model, task, &cpu_request)?;
                let mut engine = OnnxEngine::with_settings(cpu_settings)?;
                load(&mut engine).with_context(|| format!("TTS CPU retry load failed after: {provider_error}"))?;
                engine
            };
            result = execute(&engine)
                .with_context(|| format!("TTS CPU retry failed after: {provider_error}"));
            state.resident = Some(Resident {
                key: key.clone(),
                task: task.to_owned(),
                id: model.id.clone(),
                generation,
                engine,
                package_key: model.asset_key.clone(),
                readiness: None,
                provider_settings_key: serde_json::to_string(&settings.onnx)?,
                cpu_for_room: None,
            });
        }
        let resident = state
            .resident
            .as_mut()
            .context("ONNX session was not published")?;
        if result.is_ok() {
            use cluaiz_core::Modality;
            let readiness = match task {
                "text_to_speech" => Some(("text-to-speech", vec![Modality::Text])),
                "speech_to_text" => Some(("automatic-speech-recognition", vec![Modality::Audio])),
                "embedding" => {
                    let session = resident
                        .engine
                        .acquire_session()
                        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
                    let session = session
                        .lock()
                        .map_err(|_| anyhow::anyhow!("ONNX session mutex poisoned"))?;
                    Some(
                        if session.inputs().iter().any(|i| i.name() == "pixel_values") {
                            ("image-feature-extraction", vec![Modality::Image])
                        } else {
                            ("embedding", vec![Modality::Text])
                        },
                    )
                }
                _ => None,
            };
            resident.readiness =
                readiness.map(|(task, inputs)| crate::media_support::ValidatedOnnxTask {
                    task: task.into(),
                    inputs,
                });
        }
        if result.as_ref().is_err_and(|e| !onnx_engine::audio::tts::SpeechStopped::caused(e)) || keep_alive == Some(0) || filled {
            state.resident = None;
        }
        drop(state);
        if let Some(minutes) = keep_alive.filter(|v| *v > 0) {
            let owner = self.clone();
            handle.spawn(async move {
                tokio::time::sleep(Duration::from_secs(minutes as u64 * 60)).await;
                let _ =
                    tokio::task::spawn_blocking(move || owner.unload_if_current(&key, generation))
                        .await;
            });
        }
        result
    }

    fn unload_if_current(&self, key: &str, generation: u64) -> Result<bool> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("ONNX owner mutex poisoned"))?;
        let parked = state.parked.len();
        state.parked.retain(|r| !(r.key == key && r.generation == generation));
        if state.parked.len() != parked {
            return Ok(true);
        }
        if !state
            .resident
            .as_ref()
            .is_some_and(|r| r.key == key && r.generation == generation)
        {
            return Ok(false);
        }
        state.resident = None;
        Ok(true)
    }

    /// Inspect resident audio identity without exposing mutable native sessions.
    pub async fn resident_model(&self) -> Result<Option<String>> {
        let owner = self.clone();
        tokio::task::spawn_blocking(move || {
            let state = owner
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("ONNX owner mutex poisoned"))?;
            Ok(state.resident.as_ref().map(|r| r.id.clone()))
        })
        .await?
    }

    /// Whether an ONNX model is loaded or may be about to load. Never waits, see
    /// `EngineHost::other_models_resident`
    pub(crate) fn may_be_resident(&self) -> bool {
        self.state.try_lock().map_or(true, |state| state.resident.is_some() || !state.parked.is_empty())
    }

    /// Runs `during` as a request at work does: with this owner's lock held
    #[cfg(test)]
    pub(crate) fn at_work(&self, during: &dyn Fn()) {
        let _state = self.state.lock();
        during();
    }

    /// Whether any ONNX model is loaded (the active one or one kept for another task). Waits for a running
    /// request, so never call it while holding `EngineHost::model_transition`
    pub async fn any_resident(&self) -> bool {
        let owner = self.clone();
        tokio::task::spawn_blocking(move || {
            owner.state.lock().map(|state| state.resident.is_some() || !state.parked.is_empty()).unwrap_or(true)
        })
        .await
        .unwrap_or(true)
    }

    /// Trusted successful task evidence must match the current package/config identity.
    pub async fn readiness(
        &self,
        entry: &ModelRegistryEntry,
    ) -> Result<Option<crate::media_support::ValidatedOnnxTask>> {
        let model = OnnxModel::from_package(entry)?;
        let provider_settings_key = serde_json::to_string(&cluaiz_core::Settings::current().onnx)?;
        let owner = self.clone();
        tokio::task::spawn_blocking(move || {
            let state = owner
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("ONNX owner mutex poisoned"))?;
            Ok(state
                .resident
                .as_ref()
                .filter(|r| {
                    r.package_key == model.asset_key
                        && r.provider_settings_key == provider_settings_key
                })
                .and_then(|r| r.readiness.clone()))
        })
        .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_tts_budget_counts_external_weights_once_and_rejects_escape() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        std::fs::write(dir.join("graph"), b"1234")?;
        std::fs::write(dir.join("weights"), vec![0_u8; 128])?;
        let graph = cluaiz_models::prober::OnnxProbeResult {
            file: "graph".into(), external_files: vec!["weights".into(), "weights".into()], ..Default::default()
        };
        assert_eq!(graph_asset_bytes(&dir, &[graph.clone(), graph.clone()])?, 132);
        let outside = tempfile::NamedTempFile::new()?;
        let mut escaping = graph;
        escaping.external_files = vec![outside.path().to_string_lossy().into_owned()];
        assert!(graph_asset_bytes(&dir, &[escaping]).unwrap_err().to_string().contains("escape"));
        Ok(())
    }

    #[test]
    fn test_expiry_rejects_old_request_and_different_model() -> Result<()> {
        let host = OnnxHost::default();
        host.state
            .lock()
            .map_err(|_| anyhow::anyhow!("Test mutex poisoned"))?
            .resident = Some(Resident {
            task: "embedding".into(),
            key: "current".into(),
            id: "selected".into(),
            generation: 2,
            engine: OnnxEngine::with_settings(Default::default())?,
            package_key: "fixture".into(),
            readiness: None,
            provider_settings_key: "fixture".into(),
            cpu_for_room: None,
        });
        assert!(!host.unload_if_current("current", 1)?);
        assert!(!host.unload_tts()?, "Switching TTS backends must preserve an embedding/STT resident");
        assert!(!host.unload_if_current("previous", 2)?);
        assert!(host.unload_if_current("current", 2)?);
        assert!(!host.unload_if_current("current", 2)?);
        assert!(!host.unload_tts()?);
        Ok(())
    }
}
