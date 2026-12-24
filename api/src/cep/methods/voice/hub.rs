use super::{
    access::*,
    hearing::Hearing,
    models::Models,
    recheck::Check,
    report::{hand_on, Report},
    say,
};
use crate::voice::{
    call::Call,
    commands::Commands,
    echo::{Echo, Sounding},
    leases::{Calls, Error, Lease},
    refusal::conflict,
    session::{Owner, Turn},
    unsaid::Unsaid,
};
use cluaiz_cep::{CepError, TaskStore};
use cluaiz_core::VoiceSettings;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, PoisonError, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;
/// Events a client may fall behind before its cursor expires. Those of the current turn are all kept, so
/// a client that was away gets every sentence
const EVENTS: usize = 512;
/// With them: the longest answer that `voice.max_spoken_characters` allows has about 5500 sentences
const TURN_EVENTS: usize = 8192;
pub(super) type Hub = Arc<Mutex<Option<Pool>>>;
pub(super) struct Pool {
    calls: Calls,
    lanes: HashMap<Uuid, Lane>,
    ended: VecDeque<(Lease, String, Instant)>,
    keep: Duration,
}
/// The lock on the log of each chat, while somebody has it: a call, a question that is still written, or
/// the result of a job that is told without a call
type Logs = HashMap<String, Weak<Mutex<()>>>;
static LOGS: LazyLock<std::sync::Mutex<Logs>> = LazyLock::new(Default::default);
/// The lock of `chat`: the same for all who hold it at a time
pub(super) fn chat_log(chat: &str) -> Arc<Mutex<()>> {
    let mut logs = LOGS.lock().unwrap_or_else(PoisonError::into_inner);
    logs.retain(|_, log| log.strong_count() > 0);
    if let Some(log) = logs.get(chat).and_then(Weak::upgrade) {
        return log;
    }
    let log = Arc::default();
    logs.insert(chat.to_owned(), Arc::downgrade(&log));
    log
}
pub(super) struct Lane {
    pub owner: Owner,
    pub lease: Lease,
    pub models: Models,
    pub turn: Option<Turn>,
    pub notify: Arc<Notify>,
    pub latest: u64,
    pub events: VecDeque<Value>,
    /// The newest event that is no longer kept because there were too many: a cursor before it has expired
    pub dropped: u64,
    pub commands: Commands,
    pub ack: Option<[u8; 32]>,
    pub rate: u32,
    /// The highest chunk of this turn the client was sent
    pub sent: u64,
    /// The first chunk of each sentence of this turn, and the number of the sentence
    pub sentences: Vec<(u64, u32)>,
    pub start: Value,
    /// Held while a question is answered and written to the chat (`chat_log`)
    pub log: Arc<Mutex<()>>,
    /// What the user said in turns that were stopped early
    pub words: Unsaid,
    /// The recording that is open now
    pub hearing: Option<Hearing>,
    /// What jobs have to tell, one turn each
    pub reports: VecDeque<Report>,
    /// The report of the current turn, until its first sound
    pub telling: Option<Report>,
    /// `report::serve` waits for a quiet moment
    pub serving: bool,
    /// What the running jobs did since the user last heard of it
    pub news: say::News,
    /// The current turn says something by itself (`say`)
    pub saying: bool,
    /// What was said so and is not in the chat log yet
    pub said: Vec<say::Said>,
    /// The look for work that was promised and not given out, after the last answer
    pub check: Check,
    /// Such work could not be given out: the call has to say so
    pub refused: Option<say::Refused>,
    /// What the voice says, and what was heard of it while the current question was recorded
    pub echo: Echo,
    pub sounding: Sounding,
    /// The last sound: a packet, or the end of a turn
    pub quiet_since: Instant,
}
impl Lane {
    pub fn push(&mut self, kind: &str, body: Value) {
        self.latest += 1;
        let generation = self.turn.as_ref().map(|t| t.generation);
        while self.events.len() >= EVENTS {
            let current = generation.is_some() && self.events[0]["generation"] == json!(generation);
            if current && self.events.len() < TURN_EVENTS {
                break;
            }
            let oldest = self.events.pop_front();
            self.dropped = oldest.and_then(|e| e["id"].as_u64()).unwrap_or(self.dropped);
        }
        self.events
            .push_back(json!({"id":self.latest,"type":kind,"generation":generation,"data":body}));
        self.notify.notify_waiters();
    }
    /// Tells a text that is not finished: it takes the place of the one before
    pub fn push_latest(&mut self, kind: &str, body: Value) {
        self.forget(kind);
        self.push(kind, body);
    }
    /// Takes out what is no longer true. The IDs of the other events stay as they are
    pub fn forget(&mut self, kind: &str) {
        self.events.retain(|e| e["type"] != kind);
    }
    pub fn reset(&mut self) {
        self.sent = 0;
        self.rate = 0;
        self.sentences.clear();
        self.turn = None;
        self.saying = false;
        self.quiet_since = Instant::now();
        self.notify.notify_waiters();
    }
}
/// What `voice.start` asks the pool for
pub(super) struct Wanted {
    pub owner: Owner,
    pub request_id: String,
    pub digest: [u8; 32],
    pub models: Models,
    pub take_over: bool,
}
impl Pool {
    pub fn open(tasks: Arc<TaskStore>, hub: &Hub) -> Result<Self, CepError> {
        let calls = Calls::new(tasks, 1, 1, Duration::from_secs(120))
            .map_err(|_| CepError::internal("voice.start"))?;
        let weak = Arc::downgrade(hub);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let Some(h) = weak.upgrade() else { break };
                let mut guard = h.lock().await;
                if let Some(pool) = guard.as_mut() {
                    pool.clean();
                }
            }
        });
        Ok(Self {
            calls,
            lanes: HashMap::new(),
            ended: VecDeque::new(),
            keep: Duration::from_secs(120),
        })
    }
    fn clean(&mut self) {
        self.calls.reap(Instant::now());
        self.ended.retain(|e| e.2.elapsed() < self.keep);
        let calls = &self.calls;
        self.lanes.retain(|id, lane| {
            let open = calls.contains(id);
            if !open {
                // A poll that waits on this call learns now that it is over
                lane.notify.notify_waiters();
                hand_on(lane);
                say::leave(lane);
            }
            open
        });
    }
    /// `shared_user`: authentication is off, so every device is one user and only the Engine's own
    /// limit can tell a full house. Also the lease of a new call, and whether it greets: not when it took over
    /// an open one
    pub fn start(
        &mut self,
        w: Wanted,
        limits: &VoiceSettings,
        shared_user: bool,
    ) -> Result<(Value, Option<(Lease, bool)>), CepError> {
        let per_user = if shared_user {
            limits.max_calls
        } else {
            limits.max_calls_per_user
        };
        self.keep = Duration::from_secs(limits.lease_seconds);
        self.calls.set_limits(limits.max_calls, per_user, self.keep);
        let owner = w.owner.clone();
        self.clean();
        let before: Vec<Uuid> = self.lanes.values().filter(|v| v.owner == owner).map(|v| v.lease.call).collect();
        let started = self
            .calls
            .start_or_replace(owner, &w.request_id, w.digest, w.take_over);
        let l = started.map_err(|e| match e {
            Error::ChatHasCall { own } => {
                let message = if own {
                    "You have an open call on this chat. Start with take_over to replace it"
                } else {
                    "Another member has an open call on this chat"
                };
                conflict("chat_has_call", message, json!({ "own": own }))
            }
            Error::Busy => conflict(
                "voice_busy",
                "All calls are taken",
                json!({ "limit": limits.max_calls }),
            ),
            Error::UserLimit => {
                let message = format!("One user may have {per_user} open calls. End one first");
                conflict("voice_limit", &message, json!({ "limit": per_user }))
            }
            Error::Conflict => conflict(
                "request_conflict",
                "This request ID was already used",
                Value::Null,
            ),
            _ => invalid("request_id", "1 to 128 characters"),
        })?;
        self.clean();
        let mut start = json!({"call_id":l.call.to_string(),"lease_id":l.client.to_string(),"state":"listening","epoch":1,"settings":w.models.settings,"coverage":w.models.coverage,"next_seq":1});
        if let Some(why) = w.models.no_jobs(cluaiz_core::Settings::current().serving.slots) {
            start["no_jobs"] = why;
        }
        let lane = self.lanes.entry(l.call).or_insert_with(|| Lane {
            // The last call on this chat may be over while its question is still written
            log: chat_log(&w.owner.chat),
            owner: w.owner,
            lease: l.clone(),
            models: w.models,
            start,
            turn: None,
            latest: 0,
            events: VecDeque::new(),
            dropped: 0,
            commands: Commands::default(),
            ack: None,
            rate: 0,
            sent: 0,
            sentences: Vec::new(),
            words: Unsaid::default(),
            hearing: None,
            reports: VecDeque::new(),
            telling: None,
            serving: false,
            news: say::News::default(),
            saying: false,
            said: Vec::new(),
            check: Check::default(),
            refused: None,
            echo: Echo::default(),
            sounding: Sounding::default(),
            quiet_since: Instant::now(),
            notify: Arc::new(Notify::new()),
        });
        // The same request came again when `before` has its call
        let new = !before.contains(&l.call);
        Ok((lane.start.clone(), new.then(|| (lane.lease.clone(), before.is_empty()))))
    }
    /// The installed chat model of every open call: a job with another one would stop them
    pub fn chat_models(&mut self) -> Vec<String> {
        self.clean();
        let installed = self.lanes.values().filter(|v| !v.models.cloud);
        installed.map(|v| v.models.settings.chat.clone()).collect()
    }
    /// The open call of `owner` on the chat
    pub fn lane_of(&mut self, owner: &Owner) -> Option<&mut Lane> {
        self.clean();
        self.lanes.values_mut().find(|v| &v.owner == owner)
    }
    /// The chat model and the approval mode of that call
    pub fn settings_of(&mut self, owner: &Owner) -> Option<(String, Option<String>)> {
        let settings = &self.lane_of(owner)?.models.settings;
        Some((settings.chat.clone(), settings.approval_mode.clone()))
    }
    pub fn owner(&self, l: &Lease, principal: &str) -> Result<Owner, CepError> {
        self.lanes
            .get(&l.call)
            .filter(|v| {
                v.owner.principal == principal && v.start["lease_id"] == l.client.to_string()
            })
            .map(|v| v.owner.clone())
            .ok_or_else(missing)
    }
    pub fn worker(&mut self, o: &Owner, l: &Lease) -> Result<(&mut Call, &mut Lane), CepError> {
        let c = self.calls.worker(o, l).map_err(|_| missing())?;
        Ok((c, self.lanes.get_mut(&l.call).ok_or_else(missing)?))
    }
    pub fn pair(&mut self, o: &Owner, l: &Lease) -> Result<(&mut Call, &mut Lane), CepError> {
        let c = self.calls.access(o, l).map_err(|_| missing())?;
        Ok((c, self.lanes.get_mut(&l.call).ok_or_else(missing)?))
    }
    pub fn end(&mut self, l: &Lease, principal: &str) -> Result<(), CepError> {
        if self.ended.iter().any(|e| &e.0 == l && e.1 == principal) {
            return Ok(());
        }
        let o = self.owner(l, principal)?;
        self.calls.end(&o, l).map_err(|_| missing())?;
        self.ended
            .push_back((l.clone(), o.principal, Instant::now()));
        self.clean();
        Ok(())
    }
}
