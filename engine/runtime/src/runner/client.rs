//! The server's end of the pipe to one model process: a thread that starts it, reads its messages and sees
//! it end, a thread that writes to it, and a task per request that hands its text to the client.

use super::frame::{self, FROM_RUNNER, TO_RUNNER};
use super::process::Process;
use super::protocol::{Data, Failure, FromRunner, ToRunner, WINDOW};
use super::Slot;
use crate::host::{error_token, PlacementRefused};
use crate::media_admission::MediaLease;
use cluaiz_core::processing::ProcessingReporter;
use llama_engine::ContextReport;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, OwnedMutexGuard};

/// Messages that may wait for the pipe; more senders wait
const QUEUE: usize = 256;
/// A model process that has not said hello by then is given up (loading the GPU libraries is part of it)
const HELLO_WAIT: Duration = Duration::from_secs(120);
/// A message that stays unfinished this long, three looks in a row, means a process that no longer writes
const STALL_LOOK: Duration = Duration::from_secs(5);
/// How long an unload waits for a client that takes nothing of its finished answer, and for all of them
const UNREAD_PAUSE: Duration = Duration::from_secs(2);
const UNREAD_WAIT: Duration = Duration::from_secs(10);

pub(super) enum Outgoing {
    /// The frame up to its data, and the data
    Message(Vec<u8>, Vec<Data>),
    /// Close the pipe; the process then ends
    Close,
}

enum Event {
    Pieces(Vec<String>),
    End,
}

type Answer = Box<dyn FnOnce(Result<serde_json::Value, Failure>) + Send>;

/// What the server keeps for a request until the model process has finished it
struct Request {
    events: mpsc::Sender<Event>,
    progress: Option<ProcessingReporter>,
    context: Option<OwnedMutexGuard<Option<ContextReport>>>,
    _lease: Option<MediaLease>,
}

pub(crate) struct Client {
    out: mpsc::Sender<Outgoing>,
    process: Option<Process>,
    requests: Mutex<HashMap<u64, Request>>,
    calls: Mutex<HashMap<u64, Answer>>,
    next: AtomicU64,
    /// Pieces of text the clients took, of all requests
    taken: AtomicU64,
    /// Odd while a message is being read (`frame::read`)
    progress: AtomicU64,
    /// The server closed the pipe itself: the end is no crash
    closing: AtomicBool,
    /// Why nothing more comes from this process
    ended: OnceLock<String>,
    settings: tokio::sync::Mutex<Option<cluaiz_core::ActiveUserSettings>>,
}

/// What a request brings besides its message
pub(super) struct Caller {
    pub text: mpsc::Sender<String>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub skip: Option<Arc<AtomicBool>>,
    pub progress: Option<ProcessingReporter>,
    pub context: Option<OwnedMutexGuard<Option<ContextReport>>>,
    pub lease: Option<MediaLease>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Client {
    /// Starts `program` as a model process and waits until it is ready
    pub(super) async fn start(slot: &Arc<Slot>, program: std::path::PathBuf, version: String) -> anyhow::Result<Arc<Self>> {
        let slot = Arc::downgrade(slot);
        Self::open(slot, version, HELLO_WAIT, STALL_LOOK, move || {
            let (process, output, input) = Process::start(&program).map_err(|e| anyhow::anyhow!("cannot start the model process {}: {e}", program.display()))?;
            Ok((Some(process), output, input))
        })
        .await
    }

    /// `connect` runs on the reader thread, which lives as long as the process (`Process::start`)
    async fn open<R: Read, W: Write + Send + 'static>(
        slot: Weak<Slot>,
        version: String,
        hello_wait: Duration,
        stall_look: Duration,
        connect: impl FnOnce() -> anyhow::Result<(Option<Process>, R, W)> + Send + 'static,
    ) -> anyhow::Result<Arc<Self>> {
        let (ready, hello) = oneshot::channel();
        let (made, client) = oneshot::channel();
        let runtime = tokio::runtime::Handle::current();
        std::thread::Builder::new().name("model-process".into()).spawn(move || {
            let (process, output, input) = match connect() {
                Ok(parts) => parts,
                Err(error) => return drop(ready.send(Err(error))),
            };
            let (out, messages) = mpsc::channel(QUEUE);
            let client = Arc::new(Self {
                out,
                process,
                requests: Mutex::default(),
                calls: Mutex::default(),
                next: AtomicU64::new(1),
                taken: AtomicU64::new(0),
                progress: AtomicU64::new(0),
                closing: AtomicBool::new(false),
                ended: OnceLock::new(),
                settings: tokio::sync::Mutex::new(None),
            });
            let writer = std::thread::Builder::new().name("model-process-input".into()).spawn(move || write_messages(messages, input));
            if let Err(error) = writer {
                client.kill();
                return drop(ready.send(Err(error.into())));
            }
            let _ = made.send(client.clone());
            runtime.spawn(watch(Arc::downgrade(&client), stall_look));
            client.read_messages(output, &slot, &version, ready, &runtime);
        })?;
        match tokio::time::timeout(hello_wait, hello).await {
            Ok(Ok(started)) => started,
            Ok(Err(_)) => anyhow::bail!("the model process ended before it was ready"),
            Err(_) => {
                if let Ok(client) = client.await {
                    client.kill();
                }
                anyhow::bail!("the model process was not ready after {} s", hello_wait.as_secs())
            }
        }
    }

    fn read_messages(self: &Arc<Self>, output: impl Read, slot: &Weak<Slot>, version: &str, ready: oneshot::Sender<anyhow::Result<Arc<Self>>>, runtime: &tokio::runtime::Handle) {
        let mut output = std::io::BufReader::with_capacity(64 * 1024, output);
        let mut ready = Some(ready);
        let why = loop {
            let message = match frame::read(&mut output, FROM_RUNNER, &self.progress) {
                Ok(Some((text, _))) => serde_json::from_slice(&text).map_err(|e| format!("it sent an unreadable message: {e}")),
                Ok(None) => break String::new(),
                Err(error) => Err(format!("it sent {error}")),
            };
            let handled = message.and_then(|message| match message {
                FromRunner::Hello { version: theirs } if theirs != version => {
                    Err(format!("the program on disk is version {theirs} now and this server is {version}: restart the server"))
                }
                FromRunner::Hello { .. } => match ready.take().map(|ready| ready.send(Ok(self.clone()))) {
                    Some(Err(_)) => Err("it was ready too late".to_string()),
                    _ => Ok(()),
                },
                message => self.handle(message, slot, runtime),
            });
            if let Err(why) = handled {
                break why;
            }
        };
        self.end(why, slot, runtime);
        // The process could not say hello: the caller learns why
        if let Some(ready) = ready {
            let why = self.ended.get().cloned().unwrap_or_default();
            let _ = ready.send(Err(anyhow::anyhow!("the model process did not start: {why}")));
        }
    }

    /// Never waits for a client: a request's channel has room for all it may send ahead
    fn handle(&self, message: FromRunner, slot: &Weak<Slot>, runtime: &tokio::runtime::Handle) -> Result<(), String> {
        match message {
            FromRunner::Hello { .. } => {}
            FromRunner::Text { id, pieces } => {
                if let Some(request) = lock(&self.requests).get(&id) {
                    if let Err(mpsc::error::TrySendError::Full(_)) = request.events.try_send(Event::Pieces(pieces)) {
                        return Err("it sent more text than it was asked for".into());
                    }
                }
            }
            FromRunner::Progress { id, event } => {
                let progress = lock(&self.requests).get(&id).and_then(|r| r.progress.clone());
                if let Some(progress) = progress {
                    // The model process counts prepared parts; the request's reporter knows the uploads behind them
                    let attachment = event.attachment.map(|a| progress.attachment(a.message_index, a.part_index));
                    progress.emit(event.stage, event.state, attachment, event.work);
                }
            }
            FromRunner::End { id, timings, thinking, context } => {
                let request = lock(&self.requests).remove(&id);
                let context = context.map(|report| ContextReport { timings, thinking: thinking.clone(), ..report });
                if let Some(slot) = slot.upgrade() {
                    runtime.block_on(slot.finished(timings, thinking, context.clone()));
                }
                if let Some(mut request) = request {
                    // Written before the stream ends
                    if let Some(report) = request.context.as_deref_mut() {
                        *report = context;
                    }
                    drop(request.context.take());
                    let _ = request.events.try_send(Event::End);
                }
            }
            FromRunner::Reply { call, result } => {
                if let Some(answer) = lock(&self.calls).remove(&call) {
                    answer(result);
                }
            }
            FromRunner::State(state) => {
                if let Some(slot) = slot.upgrade() {
                    runtime.block_on(slot.show(state.map(|state| *state)));
                }
            }
            FromRunner::Projector(projector) => {
                if let Some(slot) = slot.upgrade() {
                    *lock(&slot.projector) = projector;
                }
            }
            FromRunner::Margins(measured) => {
                measured.iter().for_each(|(key, gb)| cluaiz_plan::margin::set_key(key, *gb));
                crate::vram_use::save();
            }
            FromRunner::LoadEvent { event } => crate::load_events::publish(event),
            FromRunner::History { record } => crate::load_history::append(record),
            FromRunner::FreeOthers => {
                let (out, room) = (self.out.clone(), slot.upgrade().map(|slot| slot.shown.room.clone()));
                runtime.spawn_blocking(move || {
                    let freed = room.is_some_and(|room| !room.free_others("chat").is_empty());
                    if let Ok(message) = outgoing(&ToRunner::Freed { freed }, Vec::new()) {
                        let _ = out.blocking_send(message);
                    }
                });
            }
        }
        Ok(())
    }

    /// The process is gone or no longer makes sense: ends it, and with it every request it had
    fn end(&self, why: String, slot: &Weak<Slot>, runtime: &tokio::runtime::Handle) {
        let closing = self.closing.load(Ordering::Acquire);
        // After an end of the pipe the process is about to exit by itself; its exit code says why
        let patience = if why.is_empty() { Duration::from_secs(5) } else { Duration::ZERO };
        let status = self.process.as_ref().and_then(|process| process.wait(patience));
        let why = match (why.is_empty(), status) {
            (true, Some(status)) => status.to_string(),
            (true, None) => "it closed its output".to_string(),
            (false, _) => why,
        };
        let _ = self.ended.set(why.clone());
        if let Some(slot) = slot.upgrade() {
            runtime.block_on(slot.ended(self, &why, closing));
        }
        let message = if closing {
            "The model was unloaded while this request ran".to_string()
        } else {
            format!("The model process ended while this request ran ({why}). The server goes on; the next request loads the model again")
        };
        for (_, request) in lock(&self.requests).drain() {
            // Room for it: the last two places of the channel are not for text (`generate`)
            let _ = request.events.try_send(Event::Pieces(vec![error_token(&message)]));
            let _ = request.events.try_send(Event::End);
        }
        let calls = std::mem::take(&mut *lock(&self.calls));
        for (_, answer) in calls {
            answer(Err(Failure { message: message.clone(), refused: false }));
        }
    }

    pub(super) fn is_live(&self) -> bool {
        self.ended.get().is_none() && !self.closing.load(Ordering::Acquire)
    }

    fn kill(&self) {
        if let Some(process) = &self.process {
            process.kill();
        }
    }

    /// Waits while clients still take text of answers that are finished: the process has the rest of it. Ends
    /// when all have theirs, when none took any for `UNREAD_PAUSE`, and after `UNREAD_WAIT` in any case.
    pub(super) async fn delivered(&self) {
        let started = Instant::now();
        let (mut seen, mut since) = (self.taken.load(Ordering::Relaxed), started);
        while !lock(&self.requests).is_empty() && since.elapsed() < UNREAD_PAUSE && started.elapsed() < UNREAD_WAIT {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let now = self.taken.load(Ordering::Relaxed);
            if now != seen {
                (seen, since) = (now, Instant::now());
            }
        }
    }

    /// Closes the pipe: the process ends, and is killed when it does not
    pub(super) fn close(&self) {
        self.closing.store(true, Ordering::Release);
        if self.out.try_send(Outgoing::Close).is_err() {
            self.kill();
        }
    }

    pub(super) async fn send(&self, message: ToRunner, data: Vec<Data>) -> anyhow::Result<()> {
        self.out.send(outgoing(&message, data)?).await.map_err(|_| self.gone())
    }

    fn gone(&self) -> anyhow::Error {
        anyhow::anyhow!("The model process has ended ({}); the next request loads the model again", self.ended.get().map_or("its pipe is closed", String::as_str))
    }

    /// The user's settings, when they changed since the last time
    pub(super) async fn send_settings(&self) -> anyhow::Result<()> {
        let now = cluaiz_core::Settings::current();
        let mut sent = self.settings.lock().await;
        if sent.as_ref() != Some(&now) {
            self.send(ToRunner::Settings(Box::new(now.clone())), Vec::new()).await?;
            *sent = Some(now);
        }
        Ok(())
    }

    fn expect(&self, answer: Answer) -> anyhow::Result<u64> {
        let call = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.calls).insert(call, answer);
        // `end` answers what it finds after it set `ended`; this call may have come too late for that
        if self.ended.get().is_some() {
            lock(&self.calls).remove(&call);
            return Err(self.gone());
        }
        Ok(call)
    }

    pub(super) async fn call<T: serde::de::DeserializeOwned>(&self, message: impl FnOnce(u64) -> ToRunner) -> anyhow::Result<T> {
        let (tx, rx) = oneshot::channel();
        let call = self.expect(Box::new(move |result| drop(tx.send(result))))?;
        self.send(message(call), Vec::new()).await?;
        match rx.await {
            Ok(Ok(value)) => Ok(serde_json::from_value(value)?),
            Ok(Err(failure)) if failure.refused => Err(PlacementRefused(failure.message).into()),
            Ok(Err(failure)) => Err(anyhow::anyhow!(failure.message)),
            Err(_) => Err(self.gone()),
        }
    }

    /// `call` for a caller that is not async; `None` when no answer comes in `patience`
    pub(super) fn call_now<T: serde::de::DeserializeOwned>(&self, patience: Duration, message: impl FnOnce(u64) -> ToRunner) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let call = self.expect(Box::new(move |result| drop(tx.send(result)))).ok()?;
        let sent = outgoing(&message(call), Vec::new()).is_ok_and(|message| self.out.try_send(message).is_ok());
        let answer = sent.then(|| rx.recv_timeout(patience).ok()).flatten();
        lock(&self.calls).remove(&call);
        serde_json::from_value(answer?.ok()?).ok()
    }

    /// Sends a generation and hands its text to the caller, until it ends
    pub(super) async fn generate(self: Arc<Self>, message: impl FnOnce(u64) -> ToRunner, data: Vec<Data>, caller: Caller) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        // Every message has at least one piece of text, so WINDOW messages at most wait here; two places
        // for the end of the stream and its error
        let (events, received) = mpsc::channel(WINDOW + 2);
        let Caller { text, cancel, skip, progress, context, lease } = caller;
        let watched = (cancel, skip, progress.clone());
        lock(&self.requests).insert(id, Request { events, progress, context, _lease: lease });
        let sent = if self.ended.get().is_some() { Err(self.gone()) } else { self.send(message(id), data).await };
        if let Err(error) = sent {
            lock(&self.requests).remove(&id);
            let _ = text.send(error_token(error)).await;
            return;
        }
        self.deliver(id, received, text, watched).await;
    }

    async fn deliver(&self, id: u64, mut received: mpsc::Receiver<Event>, text: mpsc::Sender<String>, watched: (Option<Arc<AtomicBool>>, Option<Arc<AtomicBool>>, Option<ProcessingReporter>)) {
        let (cancel, skip, progress) = watched;
        let is_set = |flag: &Option<Arc<AtomicBool>>| flag.as_ref().is_some_and(|flag| flag.load(Ordering::SeqCst));
        let mut waiting: VecDeque<String> = VecDeque::new();
        let (mut taken, mut stopped, mut skipped) = (0, false, false);
        // The flags are plain atomics that the model reads between tokens; here they are looked at as often
        let mut look = tokio::time::interval(Duration::from_millis(20));
        loop {
            tokio::select! {
                event = received.recv(), if waiting.is_empty() => match event {
                    Some(Event::Pieces(pieces)) => waiting.extend(pieces),
                    Some(Event::End) | None => return,
                },
                room = text.reserve(), if !waiting.is_empty() => {
                    let (Ok(room), Some(piece)) = (room, waiting.pop_front()) else { break };
                    room.send(piece);
                    self.taken.fetch_add(1, Ordering::Relaxed);
                    taken += 1;
                    if taken >= WINDOW / 4 {
                        let _ = self.send(ToRunner::Credit { id, pieces: std::mem::take(&mut taken) }, Vec::new()).await;
                    }
                }
                _ = text.closed() => break,
                _ = look.tick() => {
                    let stop = match &cancel {
                        Some(cancel) => cancel.load(Ordering::SeqCst),
                        None => cluaiz_core::GLOBAL_CANCEL_SIGNAL.load(Ordering::SeqCst),
                    };
                    if !stopped && (stop || progress.as_ref().is_some_and(|p| p.cancelled())) {
                        stopped = true;
                        let _ = self.send(ToRunner::Cancel { id, gone: false }, Vec::new()).await;
                    }
                    if !skipped && is_set(&skip) {
                        skipped = true;
                        let _ = self.send(ToRunner::SkipReasoning { id }, Vec::new()).await;
                    }
                }
            }
        }
        // Nobody reads any more. `requests` keeps the media permit until the model has really stopped.
        let _ = self.send(ToRunner::Cancel { id, gone: true }, Vec::new()).await;
    }
}

fn write_messages(mut messages: mpsc::Receiver<Outgoing>, input: impl Write) {
    let mut input = std::io::BufWriter::with_capacity(64 * 1024, input);
    while let Some(Outgoing::Message(message, data)) = messages.blocking_recv() {
        let written = input.write_all(&message).and_then(|()| {
            for data in &data {
                match data {
                    Data::Image(image) => input.write_all(image.pixels())?,
                    Data::Audio(audio) => frame::write_samples(&mut input, audio.samples())?,
                }
            }
            input.flush()
        });
        if let Err(error) = written {
            tracing::warn!("Cannot write to the model process: {error}");
            return;
        }
    }
}

/// An error when the message is too large: only its own request fails then
fn outgoing(message: &ToRunner, data: Vec<Data>) -> std::io::Result<Outgoing> {
    Ok(Outgoing::Message(frame::encode(message, data.iter().map(Data::len).sum(), TO_RUNNER)?, data))
}

/// Kills a process that began a message and does not finish it; its reader then sees the end of the pipe
async fn watch(client: Weak<Client>, look: Duration) {
    let (mut seen, mut times) = (0, 0);
    loop {
        tokio::time::sleep(look).await;
        let Some(client) = client.upgrade().filter(|client| client.ended.get().is_none()) else { return };
        let now = client.progress.load(Ordering::Acquire);
        times = if now % 2 == 1 && now == seen { times + 1 } else { 0 };
        seen = now;
        if times >= 2 {
            tracing::error!("The model process stopped in the middle of a message; it is ended");
            client.kill();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{runner::Shown, stream_error};
    use std::io::{pipe, PipeReader, PipeWriter};

    /// A client on two pipes, and the ends a model process would hold. No host behind it: an end is not
    /// written to the load history of this machine.
    async fn connect(stall_look: Duration) -> (Arc<Client>, PipeReader, PipeWriter) {
        connect_to(Weak::new(), stall_look).await
    }

    async fn connect_to(slot: Weak<Slot>, stall_look: Duration) -> (Arc<Client>, PipeReader, PipeWriter) {
        let (input, to_server) = pipe().unwrap();
        let (from_server, output) = pipe().unwrap();
        let mut writer = to_server.try_clone().unwrap();
        writer.write_all(&frame::encode(&FromRunner::Hello { version: "1".into() }, 0, FROM_RUNNER).unwrap()).unwrap();
        let client = Client::open(slot, "1".into(), HELLO_WAIT, stall_look, move || Ok((None, input, output))).await.unwrap();
        (client, from_server, to_server)
    }

    fn say(pipe: &mut PipeWriter, message: FromRunner) {
        pipe.write_all(&frame::encode(&message, 0, FROM_RUNNER).unwrap()).unwrap();
    }

    fn hear(pipe: &mut PipeReader) -> ToRunner {
        serde_json::from_slice(&frame::read(pipe, TO_RUNNER, &AtomicU64::new(0)).unwrap().unwrap().0).unwrap()
    }

    fn ask(client: &Arc<Client>, cancel: Option<Arc<AtomicBool>>) -> mpsc::Receiver<String> {
        let (text, received) = mpsc::channel(WINDOW);
        let caller = Caller { text, cancel, skip: None, progress: None, context: None, lease: None };
        tokio::spawn(client.clone().generate(|id| ToRunner::CountTokens { call: id, texts: Vec::new() }, Vec::new(), caller));
        received
    }

    /// Reads the request and returns its id
    fn asked(pipe: &mut PipeReader) -> u64 {
        match hear(pipe) {
            ToRunner::CountTokens { call, .. } => call,
            _ => panic!("another message"),
        }
    }

    async fn text_and_error(mut received: mpsc::Receiver<String>) -> (String, Option<String>) {
        let (mut text, mut failure) = (String::new(), None);
        let read = async {
            while let Some(piece) = received.recv().await {
                match stream_error(&piece) {
                    Some(error) => assert!(failure.replace(error.to_string()).is_none(), "two errors"),
                    None => text.push_str(&piece),
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), read).await.expect("the stream never ended");
        (text, failure)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_broken_message_ends_every_request_with_one_error() {
        let good = frame::encode(&FromRunner::State(None), 0, FROM_RUNNER).unwrap();
        let mut too_long = good.clone();
        too_long[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        let unreadable = frame::encode(&"no message of ours", 0, FROM_RUNNER).unwrap();
        // The process ended; a cut message; a stray print; a wrong length; JSON that is no message
        for broken in [Vec::new(), good[..good.len() - 3].to_vec(), b"ggml: warning\n".to_vec(), too_long, unreadable] {
            let (client, mut from_server, mut to_server) = connect(STALL_LOOK).await;
            let first = ask(&client, None);
            let id = asked(&mut from_server);
            let second = ask(&client, None);
            asked(&mut from_server);
            say(&mut to_server, FromRunner::Text { id, pieces: vec!["Hel".into(), "lo".into()] });
            to_server.write_all(&broken).unwrap();
            drop(to_server);
            let (text, error) = text_and_error(first).await;
            assert_eq!(text, "Hello");
            assert!(error.unwrap().contains("The server goes on"));
            assert!(text_and_error(second).await.1.is_some());
            assert!(!client.is_live());
            assert!(client.call::<()>(|call| ToRunner::Unload { call }).await.is_err());
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_that_never_ends_is_noticed() {
        let (client, _from_server, mut to_server) = connect(Duration::from_millis(50)).await;
        to_server.write_all(b"CzR\x01").unwrap();
        let begun = client.progress.load(Ordering::Acquire);
        // There is no process to kill here; `watch` ends when it would have killed it
        tokio::time::timeout(Duration::from_secs(5), watch(Arc::downgrade(&client), Duration::from_millis(50))).await.expect("nobody noticed");
        assert!(client.progress.load(Ordering::Acquire) >= begun);
    }

    /// The process sends more than it may: a client who does not read must not fill the server's memory
    #[tokio::test(flavor = "multi_thread")]
    async fn text_beyond_the_window_ends_the_process_and_a_stop_goes_out_meanwhile() {
        let (client, mut from_server, mut to_server) = connect(STALL_LOOK).await;
        let cancel = Arc::new(AtomicBool::new(false));
        let unread = ask(&client, Some(cancel.clone()));
        let id = asked(&mut from_server);
        for _ in 0..WINDOW {
            say(&mut to_server, FromRunner::Text { id, pieces: vec!["a".into()] });
        }
        cancel.store(true, Ordering::SeqCst);
        let stop = tokio::task::spawn_blocking(move || loop {
            match hear(&mut from_server) {
                ToRunner::Credit { .. } => {}
                message => return matches!(message, ToRunner::Cancel { gone: false, .. }),
            }
        });
        assert!(tokio::time::timeout(Duration::from_secs(5), stop).await.expect("no stop").unwrap());
        assert!(client.is_live());
        // The client's own channel holds WINDOW, the request's WINDOW + 2, one is between them
        for _ in 0..2 * WINDOW {
            if to_server.write_all(&frame::encode(&FromRunner::Text { id, pieces: vec!["b".into()] }, 0, FROM_RUNNER).unwrap()).is_err() {
                break;
            }
        }
        let ended = async { while client.is_live() { tokio::time::sleep(Duration::from_millis(10)).await } };
        tokio::time::timeout(Duration::from_secs(5), ended).await.expect("it may send without end");
        assert!(unread.len() <= WINDOW);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_that_leaves_stops_its_generation() {
        let (client, mut from_server, _to_server) = connect(STALL_LOOK).await;
        drop(ask(&client, None));
        asked(&mut from_server);
        assert!(matches!(hear(&mut from_server), ToRunner::Cancel { gone: true, .. }));
    }

    /// The model process keeps the text a client has not taken; the unload must not throw it away
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unload_leaves_a_finished_answer_to_a_client_that_is_behind() {
        let slot = Slot::new(Shown::default());
        let (client, mut from_server, mut to_server) = connect_to(Arc::downgrade(&slot), STALL_LOOK).await;
        *lock(&slot.client) = Some(client.clone());
        let answer = ask(&client, None);
        let id = asked(&mut from_server);
        // The process: a finished answer of three windows, sent as the client takes it; it ends with the pipe
        std::thread::spawn(move || {
            let (mut credit, mut left, mut ended) = (WINDOW, 3 * WINDOW, false);
            loop {
                while credit > 0 && left > 0 {
                    say(&mut to_server, FromRunner::Text { id, pieces: vec!["a".into()] });
                    (credit, left) = (credit - 1, left - 1);
                }
                if left == 0 && !std::mem::replace(&mut ended, true) {
                    say(&mut to_server, FromRunner::End { id, timings: None, thinking: None, context: None });
                }
                let Ok(Some((text, _))) = frame::read(&mut from_server, TO_RUNNER, &AtomicU64::new(0)) else { return };
                match serde_json::from_slice(&text).unwrap() {
                    ToRunner::Credit { pieces, .. } => credit += pieces,
                    ToRunner::Unload { call } => say(&mut to_server, FromRunner::Reply { call, result: Ok(serde_json::Value::Null) }),
                    _ => {}
                }
            }
        });
        let unload = tokio::spawn(async move { slot.close().await });
        // The client reads on only after the model is gone
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (text, error) = text_and_error(answer).await;
        assert_eq!((text.len(), error), (3 * WINDOW, None));
        tokio::time::timeout(Duration::from_secs(5), unload).await.expect("the unload never ends").unwrap();
        assert!(!client.is_live());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_version_of_the_program_is_refused() {
        let (input, mut to_server) = pipe().unwrap();
        let (_from_server, output) = pipe().unwrap();
        say(&mut to_server, FromRunner::Hello { version: "2".into() });
        let error = Client::open(Weak::new(), "1".into(), HELLO_WAIT, STALL_LOOK, move || Ok((None, input, output))).await.err().unwrap();
        assert!(error.to_string().contains("restart the server"), "{error}");
    }

    #[tokio::test]
    async fn a_model_that_keeps_crashing_waits_and_then_gets_one_more_try() {
        let slot = Slot::new(Shown::default());
        let settings = cluaiz_core::ServingSettings { crash_limit: 3, crash_pause_seconds: 60, ..Default::default() };
        let crashed = |count, ago| super::super::Crashes { count, last: std::time::Instant::now() - Duration::from_secs(ago), why: "signal: 6".into() };
        let set = |count, ago| drop(lock(&slot.crashes).insert("m".into(), crashed(count, ago)));
        set(2, 0);
        assert!(slot.check_crashes("m", &settings).is_ok());
        set(3, 1);
        assert!(slot.check_crashes("m", &settings).unwrap_err().to_string().contains("3 times in a row"));
        assert!(slot.check_crashes("other", &settings).is_ok());
        assert!(slot.check_crashes("m", &cluaiz_core::ServingSettings { crash_limit: 0, ..settings.clone() }).is_ok());
        set(3, 61);
        assert!(slot.check_crashes("m", &settings).is_ok());
        // An answer that finished starts the count again
        *lock(&slot.model) = "m".into();
        slot.finished(None, None, Some(ContextReport::default())).await;
        assert!(lock(&slot.crashes).is_empty());
    }
}
