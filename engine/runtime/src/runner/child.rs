//! The model process (`cluaiz runner`): a whole `EngineHost`, driven by the server's messages on standard
//! input. Text goes back only as fast as the client takes it (`protocol::WINDOW`).

use super::frame::{self, FROM_RUNNER, TO_RUNNER};
use super::process;
use super::protocol::{attach_media, Failure, FromRunner, Generate, Input, Load, ModelState, ProjectorState, ToRunner, WINDOW};
use crate::host::{EngineHost, GenerationContext, GenerationRequest, HostResponse, MediaGeneration, PlacementRefused};
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, Notify, Semaphore};

/// Messages that may wait for the pipe. The server always reads, so this fills only while it is stopped;
/// whoever sends then waits.
const QUEUE: usize = 256;

static OUT: OnceLock<SyncSender<FromRunner>> = OnceLock::new();
/// The measurements the server knows
static KNOWN_MARGINS: Mutex<Option<HashMap<String, f64>>> = Mutex::new(None);
/// The server holds models of other kinds (`Load::others_loaded`)
static OTHERS_LOADED: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_child() -> bool {
    OUT.get().is_some()
}

pub(crate) fn others_loaded() -> bool {
    OTHERS_LOADED.load(Ordering::Acquire)
}

fn send(message: FromRunner) {
    if let Some(out) = OUT.get() {
        let _ = out.send(message);
    }
}

/// In a model process, sends `value` to the server and returns `None`; elsewhere returns it
pub(crate) fn report<T>(value: T, wrap: impl FnOnce(T) -> FromRunner) -> Option<T> {
    if !is_child() {
        return Some(value);
    }
    send(wrap(value));
    None
}

/// Sends the measurements the server does not have yet; false outside a model process
pub(crate) fn report_margins() -> bool {
    if !is_child() {
        return false;
    }
    let now = cluaiz_plan::margin::snapshot();
    let mut known = KNOWN_MARGINS.lock().unwrap_or_else(|e| e.into_inner());
    let old = known.get_or_insert_with(HashMap::new);
    let new: HashMap<_, _> = now.iter().filter(|(key, gb)| old.get(*key) != Some(*gb)).map(|(key, gb)| (key.clone(), *gb)).collect();
    if !new.is_empty() {
        *old = now;
        send(FromRunner::Margins(new));
    }
    true
}

/// A request that runs here
struct Running {
    cancel: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
    /// Also the flag the native media steps read
    progress_cancel: Option<Arc<AtomicBool>>,
    gone: Arc<AtomicBool>,
    /// `cancel` or `gone` was set
    stopped: Arc<Notify>,
    credits: Arc<Semaphore>,
}

struct Runner {
    host: EngineHost,
    running: Mutex<HashMap<u64, Arc<Running>>>,
    runtime: tokio::runtime::Handle,
}

/// Runs until the server closes the pipe. Call it first in the process, before anything prints; `prepare`
/// runs once the output is safe (logging).
pub async fn run(version: &str, prepare: impl FnOnce()) -> std::io::Result<()> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return Err(std::io::Error::other("this command is started by `cluaiz serve`, not by hand"));
    }
    let (input, output) = process::take_pipes()?;
    process::end_with_parent();
    process::crash_quietly();
    prepare();
    let (out, messages) = sync_channel(QUEUE);
    std::thread::Builder::new().name("runner-output".into()).spawn(move || write_messages(messages, output))?;
    let _ = OUT.set(out);

    let host = EngineHost::new();
    let (freed, answers) = sync_channel(1);
    let answers = Mutex::new(answers);
    host.room.register("speech or embedding", move || free_in_server(&answers));
    let runner = Arc::new(Runner { host, running: Mutex::default(), runtime: tokio::runtime::Handle::current() });
    send(FromRunner::Hello { version: version.to_string() });
    let reader = std::thread::Builder::new().name("runner-input".into()).spawn(move || {
        let mut input = std::io::BufReader::new(input);
        let progress = AtomicU64::new(0);
        loop {
            match frame::read(&mut input, TO_RUNNER, &progress) {
                Ok(Some((text, data))) => match serde_json::from_slice(&text) {
                    Ok(message) => runner.handle(message, data, &freed),
                    Err(error) => {
                        tracing::error!("Unreadable message from the server: {error}");
                        process::end_now(1)
                    }
                },
                // The server ended or closed the pipe
                Ok(None) => process::end_now(0),
                Err(error) => {
                    tracing::error!("The pipe from the server broke: {error}");
                    process::end_now(1)
                }
            }
        }
    })?;
    // The reader ends the process
    let _ = tokio::task::spawn_blocking(move || reader.join()).await;
    process::end_now(1)
}

fn write_messages(messages: Receiver<FromRunner>, mut output: impl Write) {
    while let Ok(message) = messages.recv() {
        // A report too large for a frame must not end the process: its request ends with the reason
        let frame = frame::encode(&message, 0, FROM_RUNNER).or_else(|error| {
            let message = match message {
                FromRunner::Reply { call, .. } => FromRunner::Reply { call, result: Err(Failure { message: error.to_string(), refused: false }) },
                FromRunner::End { id, .. } => FromRunner::End { id, timings: None, thinking: None, context: None },
                FromRunner::Text { id, .. } => FromRunner::Text { id, pieces: vec![crate::host::error_token(&error)] },
                _ => return Err(error),
            };
            frame::encode(&message, 0, FROM_RUNNER)
        });
        match frame.and_then(|frame| output.write_all(&frame)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => process::end_now(0),
            Err(error) => {
                tracing::error!("Cannot write to the server: {error}");
                process::end_now(1)
            }
        }
    }
}

/// Asks the server to free its idle models; called during a load
fn free_in_server(answers: &Mutex<Receiver<bool>>) -> bool {
    let answers = answers.lock().unwrap_or_else(|e| e.into_inner());
    while answers.try_recv().is_ok() {}
    send(FromRunner::FreeOthers);
    answers.recv_timeout(Duration::from_secs(30)).unwrap_or(false)
}

fn reply<T: serde::Serialize>(call: u64, result: anyhow::Result<T>) {
    let result = result.and_then(|value| Ok(serde_json::to_value(value)?));
    let result = result.map_err(|error| Failure { message: format!("{error:#}"), refused: error.downcast_ref::<PlacementRefused>().is_some() });
    send(FromRunner::Reply { call, result });
}

impl Runner {
    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Arc<Running>>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Never waits: what takes time runs on the runtime, so a stop is always read at once
    fn handle(self: &Arc<Self>, message: ToRunner, data: Vec<u8>, freed: &SyncSender<bool>) {
        let this = self.clone();
        match message {
            ToRunner::Settings(settings) => cluaiz_core::Settings::replace_cached(*settings),
            ToRunner::Load(load) => drop(self.runtime.spawn(async move { this.load(*load).await })),
            ToRunner::Unload { call } => drop(self.runtime.spawn(async move {
                this.host.unload_model().await;
                send(FromRunner::State(None));
                reply(call, Ok(()));
            })),
            ToRunner::ThinkingTags { call, template } => drop(self.runtime.spawn(async move {
                reply(call, Ok(this.host.get_thinking_tags(template.as_deref()).await));
            })),
            ToRunner::CountTokens { call, texts } => drop(self.runtime.spawn_blocking(move || {
                let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
                reply(call, Ok(this.host.count_tokens(&texts)));
            })),
            ToRunner::SaveKv { call, chat } => drop(self.runtime.spawn(async move {
                this.host.save_session_kv(&chat).await;
                reply(call, Ok(()));
            })),
            ToRunner::Generate(generate) => {
                let running = Arc::new(Running {
                    cancel: Arc::default(),
                    skip: Arc::default(),
                    progress_cancel: matches!(generate.input, Input::Media { progress: true, .. }).then(Arc::default),
                    gone: Arc::default(),
                    stopped: Arc::default(),
                    credits: Arc::new(Semaphore::new(WINDOW)),
                });
                // Known before the next message is read: a stop may follow at once
                self.running().insert(generate.id, running.clone());
                self.runtime.spawn(async move { this.generate(*generate, data, running).await });
            }
            ToRunner::Credit { id, pieces } => {
                if let Some(running) = self.running().get(&id) {
                    running.credits.add_permits(pieces.min(WINDOW));
                }
            }
            ToRunner::Cancel { id, gone } => {
                if let Some(running) = self.running().get(&id) {
                    running.cancel.store(true, Ordering::SeqCst);
                    if let Some(cancel) = &running.progress_cancel {
                        cancel.store(true, Ordering::SeqCst);
                    }
                    running.gone.fetch_or(gone, Ordering::SeqCst);
                    running.stopped.notify_one();
                }
            }
            ToRunner::SkipReasoning { id } => {
                if let Some(running) = self.running().get(&id) {
                    running.skip.store(true, Ordering::SeqCst);
                }
            }
            ToRunner::Freed { freed: any } => drop(freed.try_send(any)),
        }
    }

    async fn load(&self, load: Load) {
        cluaiz_plan::margin::restore(load.margins.clone());
        *KNOWN_MARGINS.lock().unwrap_or_else(|e| e.into_inner()) = Some(load.margins);
        OTHERS_LOADED.store(load.others_loaded, Ordering::Release);
        let plan = self.host.ensure_loaded(&load.model_id, std::path::Path::new(&load.model_path), &load.settings).await;
        send(FromRunner::State(self.state().await.map(Box::new)));
        reply(load.call, plan);
    }

    async fn state(&self) -> Option<ModelState> {
        let host = &self.host;
        let fingerprint = host.active_fingerprint.lock().await.clone();
        fingerprint.as_ref()?;
        Some(ModelState {
            model_id: host.active_model_id.lock().await.clone(),
            model_path: host.active_model_path.lock().await.clone(),
            fingerprint,
            plan: host.current_plan.lock().await.clone(),
            settings: host.loaded_settings.lock().await.clone(),
            context_tokens: cluaiz_core::active_context_tokens(),
            description: host.model_description().await,
            template_tags: host.template_tags.read().unwrap_or_else(|e| e.into_inner()).clone(),
        })
    }

    async fn generate(&self, generate: Generate, data: Vec<u8>, running: Arc<Running>) {
        let id = generate.id;
        let context = GenerationContext::default();
        let is_media = matches!(generate.input, Input::Media { .. });
        match self.dispatch(generate, data, &running, context.clone()).await {
            Ok(HostResponse::TokenStream(text)) => forward(id, text, &running).await,
            Ok(HostResponse::Completed(text)) => send(FromRunner::Text { id, pieces: vec![text] }),
            Ok(HostResponse::Error(error)) => send(FromRunner::Text { id, pieces: vec![crate::host::error_token(error)] }),
            Err(error) => send(FromRunner::Text { id, pieces: vec![crate::host::error_token(format!("{error:#}"))] }),
        }
        // Held by the generation until it has ended, also when nobody reads its text any more
        let context = context.lock().await.clone();
        self.running().remove(&id);
        // Of this request; the host's last ones may be of another
        let (timings, thinking) = context.as_ref().map_or((None, None), |report| (report.timings, report.thinking.clone()));
        if is_media {
            let session = self.host.active_session.lock().await;
            let projector = session.as_ref().and_then(|s| Some(ProjectorState { path: s.projector_path()?.to_path_buf(), support: s.projector_support() }));
            drop(session);
            send(FromRunner::Projector(projector));
        }
        send(FromRunner::End { id, timings, thinking, context });
    }

    async fn dispatch(&self, generate: Generate, data: Vec<u8>, running: &Running, context: GenerationContext) -> anyhow::Result<HostResponse> {
        let Generate { id, max_tokens, expected_key, chat, persist, input } = generate;
        let request = match input {
            Input::Text(prompt) => GenerationRequest::Text { prompt, expected_key, media_lease: None, chat, persist },
            Input::Media { request, settings, .. } => {
                let request = attach_media(request, &data)?;
                drop(data);
                let progress = running.progress_cancel.as_ref().map(|cancel| {
                    let send = move |event| self::send(FromRunner::Progress { id, event });
                    cluaiz_core::processing::ProcessingReporter::with_cancellation(send, cancel.clone())
                });
                let expected_key = expected_key.unwrap_or_default();
                GenerationRequest::Media(Box::new(MediaGeneration { request, expected_key, settings: *settings, progress, media_lease: None, chat }))
            }
        };
        Ok(self.host.dispatch_request(request, max_tokens, Some(running.cancel.clone()), Some(running.skip.clone()), Some(context)).await)
    }
}

/// Sends the text of one request as the client takes it; what the client has not taken waits in the
/// request's `TextQueue`. After a stop the text already made still goes out, unless the client has left.
async fn forward(id: u64, mut text: mpsc::Receiver<String>, running: &Running) {
    let mut pieces = Vec::new();
    let mut credit = false;
    loop {
        tokio::select! {
            permit = running.credits.acquire(), if !credit => {
                let Ok(permit) = permit else { return };
                permit.forget();
                credit = true;
            }
            n = text.recv_many(&mut pieces, 1 + running.credits.available_permits().min(63)), if credit => {
                if n == 0 {
                    return;
                }
                if let Ok(permits) = running.credits.try_acquire_many(n as u32 - 1) {
                    permits.forget();
                }
                credit = false;
                send(FromRunner::Text { id, pieces: std::mem::take(&mut pieces) });
            }
            _ = running.stopped.notified() => {
                if running.gone.load(Ordering::SeqCst) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_queue::TextQueue;

    /// A client that reads nothing: its text waits within the limit, and a stop ends the generation
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stop_ends_a_generation_whose_client_does_not_read() {
        let running = Arc::new(Running {
            cancel: Arc::default(),
            skip: Arc::default(),
            progress_cancel: None,
            gone: Arc::default(),
            stopped: Arc::default(),
            credits: Arc::new(Semaphore::new(WINDOW)),
        });
        let (tx, rx) = mpsc::channel(128);
        let text = TextQueue::with_limit(tx, 1024 * 1024);
        let made = Arc::new(AtomicU64::new(0));
        let (count, cancel) = (made.clone(), running.cancel.clone());
        let generation = tokio::task::spawn_blocking(move || {
            while !cancel.load(Ordering::SeqCst) && text.push("word".to_string()) {
                count.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_micros(200));
            }
            text
        });
        let stop = async {
            // As long as it takes: a short sleep of the generation is ten times longer on some machines
            let enough = 2 * WINDOW as u64 + 64;
            for _ in 0..500 {
                if made.load(Ordering::SeqCst) > enough { break }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let before = made.load(Ordering::SeqCst);
            assert!(before > enough, "the generation waits for the client after {before} pieces");
            running.cancel.store(true, Ordering::SeqCst);
            running.stopped.notify_one();
            let text = tokio::time::timeout(Duration::from_secs(5), generation).await.expect("the stop did not reach the generation").unwrap();
            // The client leaves: the text it never took goes too
            running.gone.store(true, Ordering::SeqCst);
            running.stopped.notify_one();
            text
        };
        let sending = forward(1, rx, &running);
        let (text, ()) = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(stop, sending) }).await.expect("text without credits kept the request");
        assert!(!text.push("more".into()), "a client that has left still gets text");
    }
}
