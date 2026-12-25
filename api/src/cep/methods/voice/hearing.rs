//! Transcribes while the user talks. The text goes to the client as `transcript.partial`, and what was
//! read after the last word becomes the transcript of the turn, so the turn need not wait for the model.
use super::{hub::Lane, media, models::Models, work::Desk};
use crate::voice::{
    certainty::{garbled, speechless},
    hearing::{Caption, Ear, Pass, Plan},
    leases::Lease,
    session::Owner,
};
use cluaiz_cep::Call;
use cluaiz_runtime::onnx_host::Growing;
use serde_json::json;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// How often a pass looks whether another request waits for the model
const GIVE_WAY: Duration = Duration::from_millis(25);

struct State {
    ear: Ear,
    plan: Plan,
    /// The newest packet
    seq: u64,
    /// The last packet came, or the recording was dropped
    over: bool,
    /// The pass at work and the samples it reads
    running: Option<(Pass, usize)>,
    /// The text of the last pass at a pause, and the samples it read
    whole: Option<(usize, String)>,
}
struct Shared {
    state: Mutex<State>,
    /// New sound, or the end
    news: Notify,
    /// Ends the pass at work
    stop: Notify,
    /// A pass has ended
    done: Notify,
}
impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
/// The recording that is open now. Dropping it ends the work on it
pub(super) struct Hearing {
    shared: Arc<Shared>,
    /// Epoch and generation it belongs to
    of: (u64, u64),
}
impl Drop for Hearing {
    fn drop(&mut self) {
        self.shared.state().over = true;
        self.shared.news.notify_one();
        self.shared.stop.notify_one();
    }
}
impl Hearing {
    /// A new packet of the open recording. The first one starts the work
    pub fn packet(v: &mut Lane, of: (u64, u64), (seq, pcm): (u64, &[u8]), who: (&Desk, &Call)) {
        let settings = cluaiz_core::Settings::current().voice;
        if !settings.live_transcript {
            return;
        }
        if v.hearing.as_ref().is_none_or(|h| h.of != of) {
            let mut ear = Ear::default();
            // The turn gets the sound of the stopped ones too
            ear.hear(v.words.before());
            let every = Duration::from_millis(settings.live_transcript_every_ms);
            let state = State {
                ear,
                plan: Plan::new(every, settings.live_transcript_load),
                seq,
                over: false,
                running: None,
                whole: None,
            };
            let shared = Arc::new(Shared {
                state: Mutex::new(state),
                news: Notify::new(),
                stop: Notify::new(),
                done: Notify::new(),
            });
            let ahead = Ahead {
                desk: who.0.clone(),
                call: who.1.clone(),
                owner: v.owner.clone(),
                lease: v.lease.clone(),
                models: v.models.clone(),
                epoch: of.0,
                shared: shared.clone(),
                growing: Arc::default(),
            };
            v.hearing = Some(Hearing { shared, of });
            tokio::spawn(ahead.run());
        }
        if let Some(h) = &v.hearing {
            let mut state = h.shared.state();
            let samples: Vec<i16> = pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            state.ear.hear(&samples);
            state.seq = seq;
            drop(state);
            h.shared.news.notify_one();
        }
    }
    /// The transcript of the turn, when all its voice was read already or is being read. Otherwise the
    /// model is made free and `None` comes at once. `last`: samples of the final packet
    pub async fn transcript(self, samples: &[i16], last: usize) -> Option<String> {
        let end = {
            let mut state = self.shared.state();
            state.over = true;
            let known = state.ear.samples().len();
            // Sound was left out of the turn because it was too much: the places do not fit
            if known + last != samples.len() {
                return None;
            }
            state.ear.hear(&samples[known..]);
            state.ear.voice_end()
        };
        loop {
            let done = self.shared.done.notified();
            {
                let mut state = self.shared.state();
                if let Some((_, text)) = state.whole.take_if(|(read, _)| end > 0 && *read >= end) {
                    return Some(text);
                }
                if !state.running.is_some_and(|(pass, read)| pass == Pass::Whole && read >= end) {
                    return None;
                }
            }
            done.await;
        }
    }
}
struct Ahead {
    desk: Desk,
    call: Call,
    owner: Owner,
    lease: Lease,
    models: Models,
    epoch: u64,
    shared: Arc<Shared>,
    /// What the model keeps from one pass to the next
    growing: Arc<Growing>,
}
impl Ahead {
    async fn run(self) {
        let mut caption = Caption::default();
        loop {
            let next = {
                let mut state = self.shared.state();
                if state.over {
                    return;
                }
                let next = state.plan.next(&state.ear, Instant::now());
                next.map(|pass| {
                    let samples = state.ear.samples().to_vec();
                    state.running = Some((pass, samples.len()));
                    (pass, samples, state.seq)
                })
            };
            let (pass, samples, seq) = match next {
                Ok(next) => next,
                Err(at) => {
                    let news = self.shared.news.notified();
                    match at {
                        Some(at) => drop(tokio::time::timeout_at(at.into(), news).await),
                        None => news.await,
                    }
                    continue;
                }
            };
            let (read, began) = (samples.len(), Instant::now());
            let text = tokio::select! {
                text = self.read(samples) => text,
                _ = self.shared.stop.notified() => None,
                _ = self.waited_for(), if pass == Pass::Quick => None,
            };
            let now = Instant::now();
            tracing::debug!(?pass, read, took_ms = (now - began).as_millis() as u64, made = text.is_some(), "Transcribed while the user talks");
            let clear = {
                let mut state = self.shared.state();
                state.running = None;
                let heard = &state.ear.samples()[..read];
                let clear = text.clone().filter(|text| !speechless(heard, text) && !garbled(heard, text));
                if let Some(text) = text.filter(|_| pass == Pass::Whole) {
                    state.whole = Some((read, text));
                }
                state.plan.done(pass, read, began, now);
                clear
            };
            self.shared.done.notify_waiters();
            if let Some(text) = clear.as_deref().and_then(|text| caption.hear(text, self.growing.sure(), pass)) {
                self.show(text, seq).await;
            }
        }
    }
    async fn read(&self, samples: Vec<i16>) -> Option<String> {
        let input = media::encode(samples).await.ok()?;
        media::recognize(&self.desk.ctx, &self.call, &self.models, input, Some(self.growing.clone())).await.ok()
    }
    async fn waited_for(&self) {
        while !self.desk.ctx.state.host.onnx.is_waited_for() {
            tokio::time::sleep(GIVE_WAY).await;
        }
    }
    async fn show(&self, text: &str, seq: u64) {
        let mut hub = self.desk.hub.lock().await;
        let Some(Ok((_, v))) = hub.as_mut().map(|pool| pool.worker(&self.owner, &self.lease)) else {
            return;
        };
        // After the last packet the turn tells its own text
        if v.hearing.as_ref().is_some_and(|h| Arc::ptr_eq(&h.shared, &self.shared)) {
            v.push_latest("transcript.partial", json!({"epoch":self.epoch,"seq":seq,"text":text}));
        }
    }
}
