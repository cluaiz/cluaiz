//! What the voice says without being asked: the first words of a call, and between turns what the running jobs
//! have done (`voice::talk`). Text and sound are made ready in silence, outside any turn, and a turn starts
//! only when they are there and nobody has spoken meanwhile. So the user never waits for them, and they never
//! cut anybody off. The model gets no function, only the last lines of the chat and what is new, so the
//! prompt is short: it takes no slot from a job, because one slot is always kept free for the calls.
use super::{
    aside::{self, before, running},
    hands::Tools,
    hub::Lane,
    media,
    models::Models,
    pipeline::{style, Heard, Job as TurnJob},
    work::Desk,
};
use crate::{
    handlers::chat::ingest_events::{history_messages, log_unasked, unanswered},
    voice::{board::board, leases::Lease, session::{Owner, State, Turn}, spoken::{opening, spoken}, talk},
};
use cluaiz_cep::Call;
use cluaiz_core::prompts;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::{sync::oneshot, time::sleep};
pub(super) use talk::News;
/// How often a call looks whether there is something to say
const LOOK: Duration = Duration::from_millis(250);
/// The same while a greeting waits for its moment
const SOON: Duration = Duration::from_millis(20);
/// A greeting that is not ready by then is left out
const LATE: Duration = Duration::from_secs(15);
/// The most one word on the jobs may take to be made
const LONG: Duration = Duration::from_secs(60);
/// The longest answer of the model in tokens, and what is spoken of it in characters
const TOKENS: usize = 160;
const MOST: usize = 300;
/// How often the call tries to say that work could not be given out
const TRIES: u32 = 3;

/// Text and sound that wait for a quiet moment
pub(super) struct Ready {
    pub kind: &'static str,
    pub text: String,
    pub spoken: String,
    pub tasks: Vec<String>,
    pub parts: Vec<media::Part>,
}
/// What was said and is not in the chat log yet
pub(super) struct Said {
    pub kind: &'static str,
    pub text: String,
}
/// Work the user was promised and that was not given out: it could not, or nobody can do it (`recheck`)
pub(super) struct Refused {
    pub reason: String,
    pub tries: u32,
}
struct Speaker {
    desk: Desk,
    call: Call,
    owner: Owner,
    lease: Lease,
}
/// Runs as long as the call is open. `greeting`: the voice may speak first; it is dropped when that is made or
/// left out
pub(super) async fn serve(desk: Desk, call: Call, owner: Owner, lease: Lease, greeting: Option<oneshot::Sender<()>>) {
    let s = Speaker { desk, call, owner, lease };
    if let Some(greeting) = greeting {
        s.greet(greeting).await;
    }
    while s.with(|_, _| ()).await.is_some() {
        sleep(LOOK).await;
        s.refused().await;
        s.update().await;
    }
}
impl Speaker {
    /// `None`: the call is over
    async fn with<T>(&self, f: impl FnOnce(&mut crate::voice::call::Call, &mut Lane) -> T) -> Option<T> {
        let mut lock = self.desk.hub.lock().await;
        let (c, v) = lock.as_mut()?.worker(&self.owner, &self.lease).ok()?;
        Some(f(c, v))
    }
    async fn greet(&self, making: oneshot::Sender<()>) {
        let started = Instant::now();
        let Some((m, since)) = self.with(|_, v| (v.models.clone(), v.quiet_since)).await else { return };
        let after = Duration::from_millis(m.settings.greet_after());
        if after.is_zero() || !m.speak {
            return;
        }
        let made = async {
            let chat = &self.owner.chat;
            let given = [("language", m.settings.language.as_str()), ("before", &before(chat).await), ("jobs", &running(chat).await)];
            self.make(&m, "greeting", prompts::render("voice.greet", &given), Vec::new()).await
        };
        // The first word of the user, or a report, ends it: then the talk has begun
        let begun = async { while self.untouched(since).await { sleep(LOOK).await } };
        let ready = tokio::select! {
            made = tokio::time::timeout(LATE, made) => made.ok().flatten(),
            () = begun => None,
        };
        drop(making);
        let Some(ready) = ready else { return };
        while started.elapsed() < after {
            sleep(SOON).await;
        }
        let _ = self.tell(ready, since).await;
    }
    /// Nobody has spoken since `since`, and nothing else waits to be told
    async fn untouched(&self, since: Instant) -> bool {
        self.with(|c, v| quiet(c, v) && v.quiet_since == since).await.unwrap_or(false)
    }
    /// The voice promised work that could not be given out: it says so at the next quiet moment
    async fn refused(&self) {
        let due = self.with(|c, v| {
            let due = v.models.speak && quiet(c, v);
            due.then(|| v.refused.take().map(|refused| (v.models.clone(), v.quiet_since, refused))).flatten()
        });
        let Some(Some((m, since, mut refused))) = due.await else { return };
        let given = [("language", m.settings.language.as_str()), ("before", &before(&self.owner.chat).await), ("reason", &refused.reason), ("tools", &Tools::installed().await.text())];
        let made = self.make(&m, "update", prompts::render("voice.not_started", &given), Vec::new());
        let ready = tokio::time::timeout(LONG, made).await.ok().flatten();
        let told = match ready {
            Some(ready) => self.tell(ready, since).await,
            None => false,
        };
        refused.tries += 1;
        if !told && refused.tries < TRIES {
            self.with(|_, v| v.refused.get_or_insert(refused).tries).await;
        }
    }
    async fn update(&self) {
        let due = self.with(|c, v| {
            let after = Duration::from_millis(v.models.settings.update_after());
            let due = v.models.speak && quiet(c, v) && v.news.pause(after).is_some_and(|pause| v.quiet_since.elapsed() >= pause);
            due.then(|| (v.models.clone(), v.quiet_since, v.news.take(), v.news.last.clone()))
        });
        let Some(Some((m, since, steps, last))) = due.await else { return };
        let lines: Vec<String> = steps.iter().map(|s| format!("- {}", s.line)).collect();
        let given = [("language", m.settings.language.as_str()), ("before", &before(&self.owner.chat).await), ("steps", &lines.join("\n")), ("last", if last.is_empty() { "nothing" } else { &last })];
        let tasks = talk::tasks(&steps).into_iter().map(str::to_owned).collect();
        let made = self.make(&m, "update", prompts::render("voice.update", &given), tasks);
        let ready = tokio::time::timeout(LONG, made).await.ok().flatten();
        // The same words once more would say nothing
        let ready = ready.filter(|r| !talk::same(&r.text, &last));
        let text = ready.as_ref().map(|r| r.text.clone());
        let told = match ready {
            Some(ready) => self.tell(ready, since).await,
            None => true,
        };
        self.with(|_, v| match text {
            Some(text) if told => v.news.told(&text),
            None => v.news.told(&last),
            // Somebody spoke meanwhile: it is told later, with what comes until then
            _ => v.news.put_back(steps, |task| board().job(task).is_some_and(|(_, status)| !status.over())),
        }).await;
    }
    /// Starts the turn, when nobody has spoken while the words were made
    async fn tell(&self, ready: Ready, since: Instant) -> bool {
        let turn = self.with(|c, v| {
            if !quiet(c, v) || v.quiet_since != since {
                return None;
            }
            let turn = c.speak_up()?;
            v.turn = Some(turn.clone());
            v.saying = true;
            v.push("voice.say", json!({"kind":ready.kind,"tasks":ready.tasks}));
            Some(turn)
        });
        let Some(Some(turn)) = turn.await else { return false };
        let (desk, call, owner, lease) = (self.desk.clone(), self.call.clone(), self.owner.clone(), self.lease.clone());
        tokio::spawn(TurnJob { desk, call, lease, owner, turn }.run(Heard::Ready(ready)));
        true
    }
    /// Lets the model write the words, and the voice speak them, without a turn. `None`: it did not work, and
    /// the call goes on listening
    async fn make(&self, m: &Models, kind: &'static str, ask: String, tasks: Vec<String>) -> Option<Ready> {
        let ask = json!({"tool_choice":"none","max_tokens":TOKENS,
            "messages":[{"role":"system","content":style(&m.settings)},{"role":"user","content":ask}]});
        let message = aside::ask(&self.desk, &self.call, &self.owner, m, ask).await?;
        let text = message["content"].as_str()?.trim();
        let text = opening(text, MOST).to_owned();
        let said = spoken(&text)?;
        let (speech, mut parts) = media::Speech::new();
        media::speak(&self.desk.ctx, &self.call, &Turn::ahead(), m, (1, said.clone()), &speech).await.ok()?;
        drop(speech);
        let mut all = Vec::new();
        while let Some(part) = parts.recv().await {
            all.push(part);
        }
        (!all.is_empty()).then_some(Ready { kind, text, spoken: said, tasks, parts: all })
    }
}
/// The call listens, nobody speaks, and no report waits: a report is told first
fn quiet(c: &crate::voice::call::Call, v: &Lane) -> bool {
    c.session().state() == State::Listening && !c.hears() && v.turn.is_none() && v.reports.is_empty() && v.telling.is_none()
}
/// Writes what was said into the chat, in front of what comes next. Call it with the log of the chat held
pub(super) async fn log(chat: &str, said: Vec<Said>, model: &str) {
    if said.is_empty() {
        return;
    }
    let (chat, model) = (chat.to_owned(), model.to_owned());
    let write = tokio::task::spawn_blocking(move || said.iter().for_each(|s| log_unasked(&chat, s.kind, &s.text, &model)));
    let _ = write.await;
}
/// The call is over. A chat with other messages keeps what was said; an empty one stays empty, so a greeting
/// that nobody answered makes no chat
pub(super) fn leave(v: &mut Lane) {
    let said = std::mem::take(&mut v.said);
    if said.is_empty() {
        return;
    }
    let (chat, model, log_of) = (v.owner.chat.clone(), v.models.settings.chat.clone(), v.log.clone());
    tokio::spawn(async move {
        let _held = log_of.lock_owned().await;
        let id = chat.clone();
        // While a turn of the chat is at work its answer has the next place
        let keep = tokio::task::spawn_blocking(move || !history_messages(&id).is_empty() && !unanswered(&id)).await;
        if keep.unwrap_or(false) {
            log(&chat, said, &model).await;
        }
    });
}
