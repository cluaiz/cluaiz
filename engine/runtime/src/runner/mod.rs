//! The chat model in its own process (`serving.isolate_models`). A crash of llama.cpp or of the graphics
//! driver calls `abort()`, which no Rust code can catch; in a process of its own it ends the requests on
//! that model, and the server and every other chat, call and task go on.
//!
//! The model process runs a whole `EngineHost`; the `EngineHost` of the server sends it loads and
//! generations over a private pipe and keeps a copy of what the API reads (`Shown`). See README.md here.

pub mod child;
mod client;
mod frame;
mod process;
mod protocol;

use super::{EngineHost, GenerationContext, GenerationRequest, HostResponse, ModelDescription, ThinkingTags};
use crate::load_events::{self, LoadEvent};
use crate::load_history;
use client::{Caller, Client};
use cluaiz_core::ActiveUserSettings;
use cluaiz_plan::ExecutionPlan;
use llama_engine::{ContextReport, GenerationTimings, ThinkingReport};
pub(crate) use protocol::FromRunner;
use protocol::{Generate, Input, Load, ModelState, ProjectorState, ToRunner};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// The program that serves as a model process, and its version
static PROGRAM: OnceLock<(PathBuf, String)> = OnceLock::new();

/// Lets this process run models in processes of their own: `program runner` must call `child::run`. The
/// Engine as a library inside another program never calls this and runs models in-process.
pub fn enable(program: PathBuf, version: &str) {
    let _ = PROGRAM.set((program, version.to_string()));
}

type Shared<T> = Arc<tokio::sync::Mutex<T>>;

/// The fields of `EngineHost` that say which model is loaded and how the last generation went
#[derive(Default)]
pub(super) struct Shown {
    pub current_plan: Shared<Option<ExecutionPlan>>,
    pub loaded_settings: Shared<Option<ActiveUserSettings>>,
    pub active_model_path: Shared<Option<String>>,
    pub active_model_id: Shared<Option<String>>,
    pub active_fingerprint: Shared<Option<String>>,
    pub last_timings: Shared<Option<GenerationTimings>>,
    pub last_thinking: Shared<Option<ThinkingReport>>,
    pub last_context: Shared<Option<ContextReport>>,
    pub thinking_tags_cache: Shared<Option<(Option<String>, ThinkingTags)>>,
    pub description: Arc<RwLock<Option<ModelDescription>>>,
    pub template_tags: Arc<RwLock<Option<(Option<String>, ThinkingTags)>>>,
    pub room: crate::media_room::MediaRoom,
}

/// Crashes of one model without a finished answer between them
struct Crashes {
    count: u32,
    last: Instant,
    why: String,
}

/// The model process of one `EngineHost`, when there is one
pub(super) struct Slot {
    shown: Shown,
    client: Mutex<Option<Arc<Client>>>,
    /// The client left `client`: its end is fully handled
    left: tokio::sync::Notify,
    projector: Mutex<Option<ProjectorState>>,
    /// Token counts of texts already counted for the loaded model
    counted: Mutex<HashMap<u64, usize>>,
    /// Model file the process loads or has loaded
    model: Mutex<String>,
    crashes: Mutex<HashMap<String, Crashes>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn write<T>(value: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    value.write().unwrap_or_else(|e| e.into_inner())
}

impl Slot {
    pub(super) fn new(shown: Shown) -> Arc<Self> {
        Arc::new(Self {
            shown,
            client: Mutex::default(),
            left: Default::default(),
            projector: Mutex::default(),
            counted: Mutex::default(),
            model: Mutex::default(),
            crashes: Mutex::default(),
        })
    }

    fn live(&self) -> Option<Arc<Client>> {
        lock(&self.client).clone().filter(|client| client.is_live())
    }

    /// Waits until a process that ends has ended, so two never hold a model at once
    async fn wait_until_left(&self) {
        while lock(&self.client).is_some() {
            let _ = tokio::time::timeout(Duration::from_millis(50), self.left.notified()).await;
        }
    }

    async fn start(self: &Arc<Self>) -> anyhow::Result<Arc<Client>> {
        self.wait_until_left().await;
        let (program, version) = PROGRAM.get().cloned().ok_or_else(|| anyhow::anyhow!("this program cannot start model processes"))?;
        let started = Instant::now();
        let client = Client::start(self, program, version).await?;
        *lock(&self.client) = Some(client.clone());
        // It ended before it was kept here: nobody else would take it out again
        if !client.is_live() {
            *lock(&self.client) = None;
        }
        tracing::info!("🧩 [Runner] Model process ready in {} ms", started.elapsed().as_millis());
        Ok(client)
    }

    /// Unloads the model and ends its process
    async fn close(&self) {
        let Some(client) = self.live() else { return };
        // The unload waits for running answers and saved KV, as in-process
        if let Err(error) = client.call::<()>(|call| ToRunner::Unload { call }).await {
            tracing::warn!("🧩 [Runner] Unload: {error}");
        }
        client.delivered().await;
        client.close();
        self.wait_until_left().await;
    }

    /// Shows `state` as the loaded model (`None`: nothing is loaded)
    async fn show(&self, state: Option<ModelState>) {
        let shown = &self.shown;
        *lock(&self.projector) = None;
        lock(&self.counted).clear();
        *shown.thinking_tags_cache.lock().await = None;
        let (id, path, fingerprint, plan, settings, context, description, tags) = match state {
            Some(s) => (s.model_id, s.model_path, s.fingerprint, s.plan, s.settings, s.context_tokens, s.description, s.template_tags),
            None => Default::default(),
        };
        cluaiz_core::set_active_context(path.clone().zip(context));
        *write(&shown.description) = description;
        *write(&shown.template_tags) = tags;
        *shown.current_plan.lock().await = plan;
        *shown.loaded_settings.lock().await = settings;
        *shown.active_model_id.lock().await = id;
        *shown.active_model_path.lock().await = path;
        // Last: "a model is loaded" for the readers
        *shown.active_fingerprint.lock().await = fingerprint;
    }

    async fn finished(&self, timings: Option<GenerationTimings>, thinking: Option<ThinkingReport>, context: Option<ContextReport>) {
        if context.is_some() {
            lock(&self.crashes).remove(&*lock(&self.model));
        }
        *self.shown.last_timings.lock().await = timings;
        *self.shown.last_thinking.lock().await = thinking;
        *self.shown.last_context.lock().await = context;
    }

    /// The process of `client` is gone. Runs before its requests get their error, so a client that asks
    /// again at once finds no model loaded.
    async fn ended(&self, client: &Client, why: &str, closing: bool) {
        // Not kept yet (`start`): the caller of `start` reports it
        let known = lock(&self.client).as_ref().is_some_and(|kept| std::ptr::eq(Arc::as_ptr(kept), client));
        if !closing {
            let file = lock(&self.model).clone();
            // llama.cpp's own words, written by the process before it ended; for the log, not the client
            let home = &cluaiz_core::EnvironmentManager::current().global_dir;
            let abort = llama_engine::abort_report::take_marker(home).map(|text| format!(": {text}")).unwrap_or_default();
            tracing::error!("💥 [Runner] The model process of {file} ended ({why}){abort}. The server goes on");
            let count = {
                let mut crashes = lock(&self.crashes);
                let entry = crashes.entry(file.clone()).or_insert(Crashes { count: 0, last: Instant::now(), why: String::new() });
                (entry.count, entry.last, entry.why) = (entry.count + 1, Instant::now(), why.to_string());
                entry.count
            };
            let model = self.shown.active_model_id.lock().await.clone().unwrap_or_default();
            let error = Some(format!("the model process ended ({why}), {count} in a row"));
            load_events::publish(LoadEvent { kind: Some(load_events::Kind::Unloaded), model: model.clone(), detail: error.clone(), ..Default::default() });
            load_history::append(load_history::Record {
                action: Some(load_history::Action::Unload),
                outcome: Some(load_history::Outcome::Failed),
                model,
                file,
                error,
                ..Default::default()
            });
        }
        if known {
            self.show(None).await;
            *lock(&self.client) = None;
            self.left.notify_waiters();
        }
    }

    /// Refuses to start a model that keeps crashing, until the pause is over; then one more try is made
    fn check_crashes(&self, file: &str, settings: &cluaiz_core::ServingSettings) -> anyhow::Result<()> {
        let crashes = lock(&self.crashes);
        let Some(crash) = crashes.get(file) else { return Ok(()) };
        let pause = Duration::from_secs(settings.crash_pause_seconds);
        match pause.checked_sub(crash.last.elapsed()) {
            Some(left) if settings.crash_limit > 0 && crash.count >= settings.crash_limit => anyhow::bail!(
                "The process of this model ended {} times in a row (last: {}), so it is not started again for {} s. The server and other models go on",
                crash.count, crash.why, left.as_secs() + 1
            ),
            _ => Ok(()),
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(client) = lock(&self.client).take() {
            client.close();
        }
    }
}

impl EngineHost {
    /// Whether the next load of a model with `settings` goes into a process of its own
    fn wants_runner(settings: &ActiveUserSettings) -> bool {
        if !settings.serving.isolate_models || child::is_child() {
            return false;
        }
        if PROGRAM.get().is_none() {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!("serving.isolate_models works only under `cluaiz serve`; models run inside this program"));
            return false;
        }
        true
    }

    /// `ensure_loaded` through the model process; `None` when this load belongs in this process. The caller
    /// holds `model_transition`.
    pub(super) async fn load_in_runner(&self, model_id: &str, path: &str, key: &str, settings: &ActiveUserSettings) -> Option<anyhow::Result<ExecutionPlan>> {
        if self.runner.live().is_none() {
            // A process that ended a moment ago is still shown as loaded
            self.runner.wait_until_left().await;
        }
        let wanted = Self::wants_runner(settings);
        let loaded = self.is_model_loaded_with_fingerprint(key).await;
        // The setting is read when a model loads: a loaded one stays where it is
        match self.runner.live() {
            Some(_) if wanted || loaded => {}
            Some(_) => {
                self.runner.close().await;
                return None;
            }
            None if wanted && !loaded => self.unload_model_inner().await,
            // Also after a crash: what was shown is gone, so `loaded` is false
            None => return None,
        }
        Some(self.load_there(model_id, path, loaded, settings).await)
    }

    async fn load_there(&self, model_id: &str, path: &str, loaded: bool, settings: &ActiveUserSettings) -> anyhow::Result<ExecutionPlan> {
        self.runner.check_crashes(path, &settings.serving)?;
        *lock(&self.runner.model) = path.to_string();
        let client = match self.runner.live() {
            Some(client) => client,
            None => self.runner.start().await?,
        };
        if !loaded {
            self.runner.show(None).await;
        }
        crate::vram_use::load();
        let others_loaded = self.other_models_resident();
        client.send_settings().await?;
        client
            .call(|call| {
                ToRunner::Load(Box::new(Load {
                    call,
                    model_id: model_id.to_string(),
                    model_path: path.to_string(),
                    settings: settings.clone(),
                    margins: cluaiz_plan::margin::snapshot(),
                    others_loaded,
                }))
            })
            .await
    }

    /// `dispatch_request` through the model process; gives the request back when the model is not there
    pub(super) async fn dispatch_to_runner(
        &self,
        request: GenerationRequest,
        max_tokens: usize,
        cancel: Option<Arc<AtomicBool>>,
        skip: Option<Arc<AtomicBool>>,
        context: Option<GenerationContext>,
    ) -> Result<HostResponse, (GenerationRequest, Option<GenerationContext>)> {
        let Some(client) = lock(&self.runner.client).clone() else { return Err((request, context)) };
        let mut context = match context {
            Some(context) => Some(context.lock_owned().await),
            None => None,
        };
        if let Some(report) = context.as_deref_mut() {
            *report = None;
        }
        let (expected_key, chat, persist, input, data, progress, lease) = match request {
            GenerationRequest::Text { prompt, expected_key, media_lease, chat, persist } => (expected_key, chat, persist, Input::Text(prompt), Vec::new(), None, media_lease),
            GenerationRequest::Media(media) => {
                let super::MediaGeneration { request, expected_key, settings, progress, media_lease, chat } = *media;
                let (request, data) = match protocol::detach_media(request) {
                    Ok(parts) => parts,
                    Err(error) => return Ok(HostResponse::Error(error.to_string())),
                };
                let input = Input::Media { request, settings: Box::new(settings), progress: progress.is_some() };
                (Some(expected_key), chat, true, input, data, progress, media_lease)
            }
        };
        if let Err(error) = client.send_settings().await {
            return Ok(HostResponse::Error(error.to_string()));
        }
        let (text, received) = mpsc::channel(protocol::WINDOW);
        let caller = Caller { text, cancel, skip, progress, context, lease };
        let message = move |id| ToRunner::Generate(Box::new(Generate { id, max_tokens, expected_key, chat, persist, input }));
        tokio::spawn(client.generate(message, data, caller));
        Ok(HostResponse::TokenStream(received))
    }

    /// Token counts from the model process; the texts it has not counted yet are sent
    pub(super) fn count_in_runner(&self, texts: &[&str]) -> Option<Vec<usize>> {
        use std::hash::{Hash, Hasher};
        let client = self.runner.live()?;
        let keys: Vec<u64> = texts
            .iter()
            .map(|text| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                text.hash(&mut hasher);
                hasher.finish()
            })
            .collect();
        let known: Vec<Option<usize>> = {
            let counted = lock(&self.runner.counted);
            keys.iter().map(|key| counted.get(key).copied()).collect()
        };
        let missing: Vec<String> = texts.iter().zip(&known).filter(|(_, known)| known.is_none()).map(|(text, _)| text.to_string()).collect();
        let mut new = Vec::new().into_iter();
        if !missing.is_empty() {
            let asked = missing.len();
            let counts: Option<Vec<usize>> = client.call_now(Duration::from_secs(10), |call| ToRunner::CountTokens { call, texts: missing })?;
            new = counts.filter(|counts| counts.len() == asked)?.into_iter();
        }
        let mut counted = lock(&self.runner.counted);
        if counted.len() + texts.len() > super::MAX_COUNTED_TEXTS {
            counted.clear();
        }
        keys.iter()
            .zip(known)
            .map(|(key, known)| {
                let n = known.or_else(|| new.next())?;
                counted.insert(*key, n);
                Some(n)
            })
            .collect()
    }

    /// `None`: no model process runs, so the caller answers itself
    pub(super) async fn thinking_tags_in_runner(&self, template: Option<&str>) -> Option<ThinkingTags> {
        let client = self.runner.live()?;
        let template = template.map(str::to_string);
        client.call(|call| ToRunner::ThinkingTags { call, template }).await.inspect_err(|error| tracing::warn!("🧩 [Runner] Thinking tags: {error}")).ok()
    }

    /// True when a model process was asked
    pub(super) async fn save_kv_in_runner(&self, chat: &str) -> bool {
        let Some(client) = self.runner.live() else { return false };
        if let Err(error) = client.call::<()>(|call| ToRunner::SaveKv { call, chat: chat.to_string() }).await {
            tracing::warn!("💾 [SessionKv] Could not save the KV of session {chat}: {error}");
        }
        true
    }

    /// The loaded projector of the model in the process
    pub(super) fn projector_in_runner(&self) -> Option<Option<ProjectorState>> {
        self.runner.live().map(|_| lock(&self.runner.projector).clone())
    }

    /// Ends the model process of a server that stops: running answers and a KV being saved finish first.
    /// Nothing to do for a model in this process.
    pub async fn close_runner(&self) {
        self.runner.close().await;
    }

    /// A speech or embedding model is loaded next to the chat model, or its owner is at work and may load
    /// one. Callers hold `model_transition`, and an owner that loads holds its own lock while it waits for
    /// that one: waiting for the owner here would let neither go on, so a busy owner counts as loaded.
    pub(super) fn other_models_resident(&self) -> bool {
        self.speech.may_be_resident() || self.embeddings.may_be_resident() || self.onnx.may_be_resident()
    }
}
