//! How a call hears of its jobs. What a job ends with, or asks for, waits in the call until nobody talks,
//! and is then told in a turn of its own (`serve`): one job a turn. When the user talks before the first
//! sound of it, the report steps back and comes again. Without a call the result goes into the chat alone.
use super::{
    hub::{chat_log, Hub, Lane},
    pipeline::{Heard, Job as TurnJob},
    work::Desk,
};
use crate::{
    handlers::chat::{
        ingest_events::{log_job, retract_job, unanswered},
        types::{ExternalMessage, JobResult, MessageContent},
    },
    voice::{
        board::{short, Job, Status, Told},
        leases::Lease,
        session::Owner,
    },
};
use cluaiz_agents::memory::{store_for, NewEvent};
use cluaiz_cep::Call;
use cluaiz_core::{prompts, Settings};
use serde_json::{json, Value};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{sync::Mutex, time::Instant};
/// How often a waiting report looks for a quiet moment
const LOOK: Duration = Duration::from_millis(100);
/// Quiet that is needed when somebody has begun to speak and did not end
const SPEAKING: Duration = Duration::from_secs(4);
/// A report that failed so often goes into the chat alone
const TRIES: u32 = 3;
/// How long a result waits for the turn that is at work in the chat
const TURN: Duration = Duration::from_secs(300);

pub(super) struct Report {
    desk: Desk,
    call: Call,
    pub job: Job,
    status: Status,
    text: String,
    /// It asks for this approval
    pub approval: Option<String>,
    tries: u32,
    turn: Option<InTurn>,
}
/// The turn of a call that tells a report
#[derive(Clone)]
pub(super) struct InTurn {
    call: String,
    generation: u64,
    /// The report steps back: the chat takes it out again
    back: Arc<AtomicBool>,
}
/// What the turn of a report asks the chat, and what it does before the chat takes its next question: a
/// report that stepped back meanwhile is taken out again
pub(super) struct Telling {
    pub message: ExternalMessage,
    pub after: Pin<Box<dyn Future<Output = ()> + Send>>,
}
/// Somebody speaks before the first sound of the report: it is told later
pub(super) fn step_back(v: &mut Lane) {
    if let Some(mut report) = v.telling.take() {
        report.take_back(&v.log);
        v.reports.push_front(report);
    }
}
/// The turn of the report failed before its first sound
pub(super) fn failed(v: &mut Lane) {
    let Some(mut report) = v.telling.take() else { return };
    report.take_back(&v.log);
    report.tries += 1;
    if report.tries < TRIES {
        v.reports.push_front(report);
    } else if report.approval.is_none() {
        tokio::spawn(report.alone());
    }
}
/// The reports of a call that is over: another call of the same user tells them, or the chat gets them
pub(super) fn hand_on(v: &mut Lane) {
    step_back(v);
    let left = std::mem::take(&mut v.reports);
    if !left.is_empty() {
        tokio::spawn(async move {
            for report in left {
                add(report).await;
            }
        });
    }
}
/// Quiet that a report waits for
fn quiet(after: Duration, speaking: bool, tries: u32) -> Duration {
    let least = if speaking { after.max(SPEAKING) } else { after };
    least * (1 + 4 * tries)
}
impl Report {
    pub fn new(desk: Desk, call: Call, job: Job, status: Status, text: String) -> Self {
        Self { desk, call, job, status, text, approval: None, tries: 0, turn: None }
    }
    /// The fields that name it in the log of the chat
    fn about(&self) -> Value {
        let mut about = json!({"task_id":self.job.task,"title":self.job.title,"agent":self.job.agent,
            "agent_name":self.job.agent_name,"session_id":self.job.session,"status":self.status.name()});
        if let Some(turn) = &self.turn {
            about["call_id"] = json!(turn.call);
            about["generation"] = json!(turn.generation);
        }
        about
    }
    /// It as the chat gets it: one line of what it is, then all the job wrote. A model reads only the
    /// beginning of it (`JobResult::shown`)
    pub fn message(&self) -> ExternalMessage {
        let prompt = match self.status {
            Status::Completed => "voice.job_done",
            Status::InputRequired => "voice.job_asks",
            _ => "voice.job_failed",
        };
        let head = prompts::render(prompt, &[("agent", &self.job.agent_name), ("title", &self.job.title), ("task", &short(&self.job.message))]);
        let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = format!("{head}\n\n{}", self.text.trim());
        ExternalMessage {
            role: "user".into(),
            content: MessageContent::Text(text),
            job: Some(JobResult { agent: self.job.agent.clone(), about: self.about() }),
            ..Default::default()
        }
    }
    fn telling(&self) -> Telling {
        let (chat, about, turn) = (self.job.owner.chat.clone(), self.about(), self.turn.clone());
        let after = async move {
            if turn.is_some_and(|t| t.back.load(Ordering::Acquire)) {
                retract(chat, about).await;
            }
        };
        Telling { message: self.message(), after: Box::pin(after) }
    }
    /// Nothing of it was heard. A chat turn that still writes takes it out itself (`after_turn`)
    fn take_back(&mut self, log: &Arc<Mutex<()>>) {
        let (chat, about) = (self.job.owner.chat.clone(), self.about());
        let Some(turn) = self.turn.take() else { return };
        turn.back.store(true, Ordering::Release);
        let (free, log) = (log.clone().try_lock_owned().ok(), log.clone());
        tokio::spawn(async move {
            // Taken here when nobody has it, so that the next turn of the call finds it done
            let _log = match free {
                Some(log) => log,
                None => log.lock_owned().await,
            };
            retract(chat, about).await;
        });
    }
    /// Writes it into the chat without a call, when no turn is at work there
    async fn alone(self) {
        let (chat, model) = (self.job.owner.chat.clone(), self.job.model.clone());
        let (log, last) = (chat_log(&chat), Instant::now() + TURN);
        loop {
            let held = log.clone().lock_owned().await;
            let (chat, model, message) = (chat.clone(), model.clone(), self.message());
            let wait = Instant::now() < last;
            let written = tokio::task::spawn_blocking(move || {
                let _held = held;
                if wait && unanswered(&chat) {
                    return false;
                }
                log_job(&chat, message, &model);
                true
            });
            if written.await.unwrap_or(true) {
                return;
            }
            tokio::time::sleep(LOOK * 5).await;
        }
    }
}
async fn retract(chat: String, about: Value) {
    let _ = tokio::task::spawn_blocking(move || retract_job(&chat, &about)).await;
}
/// Writes an event of a job into the log of its chat
pub(super) async fn log(chat: &str, event: NewEvent) {
    let id = chat.to_owned();
    let write = tokio::task::spawn_blocking(move || {
        let store = store_for(&id);
        store.append(&id, vec![event]).map(drop).and_then(|()| store.sync(&id).map(drop))
    });
    if !matches!(write.await, Ok(Ok(()))) {
        tracing::warn!("A job of chat {chat} was not written to its log");
    }
}
/// Tells the open call of the job's owner on the chat
pub(super) async fn tell(hub: &Hub, owner: &Owner, told: Told) {
    let Some((kind, data)) = told else { return };
    if let Some(v) = hub.lock().await.as_mut().and_then(|pool| pool.lane_of(owner)) {
        v.news.event(kind, &data);
        v.push(kind, data);
    }
}
/// Reports nobody needs any more
pub(super) async fn drop_queued(hub: &Hub, owner: &Owner, which: impl Fn(&Report) -> bool) {
    if let Some(v) = hub.lock().await.as_mut().and_then(|pool| pool.lane_of(owner)) {
        v.reports.retain(|r| !which(r));
    }
}
/// The call of the owner tells it when nobody talks. Without a call a result goes into the chat; a question
/// for an approval is on the board and in `approvals.list`
pub(super) async fn add(report: Report) {
    let (hub, owner) = (report.desk.hub.clone(), report.job.owner.clone());
    let left = {
        let mut lock = hub.lock().await;
        match lock.as_mut().and_then(|pool| pool.lane_of(&owner)) {
            Some(v) => {
                if !std::mem::replace(&mut v.serving, true) {
                    tokio::spawn(serve(report.desk.clone(), report.call.clone(), owner, v.lease.clone()));
                }
                v.reports.push_back(report);
                None
            }
            None => Some(report),
        }
    };
    if let Some(report) = left.filter(|r| r.approval.is_none()) {
        report.alone().await;
    }
}
/// Starts a turn for each waiting report, when the call listens and it is quiet. Ends with the last one
async fn serve(desk: Desk, call: Call, owner: Owner, lease: Lease) {
    let after = Duration::from_millis(Settings::current().voice.report_after_ms);
    loop {
        tokio::time::sleep(LOOK).await;
        let mut lock = desk.hub.lock().await;
        // An ended call hands its reports on (`Pool::clean`)
        let Some(Ok((c, v))) = lock.as_mut().map(|pool| pool.worker(&owner, &lease)) else {
            return;
        };
        if v.reports.is_empty() && v.telling.is_none() {
            v.serving = false;
            return;
        }
        let Some(tries) = v.reports.front().map(|r| r.tries) else { continue };
        if v.quiet_since.elapsed() < quiet(after, c.hears(), tries) {
            continue;
        }
        let Some(turn) = c.speak_up() else { continue };
        let Some(mut report) = v.reports.pop_front() else { continue };
        let back = Arc::default();
        report.turn = Some(InTurn { call: lease.call.to_string(), generation: turn.generation, back });
        v.turn = Some(turn.clone());
        let mut told = report.job.event(&report.text);
        told["status"] = json!(report.status.name());
        v.push("job.report", told);
        let telling = report.telling();
        v.telling = Some(report);
        let job = TurnJob { desk: desk.clone(), call: call.clone(), lease: lease.clone(), owner: owner.clone(), turn };
        drop(lock);
        tokio::spawn(job.run(Heard::Report(telling)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_waits_longer_while_somebody_speaks_and_after_it_failed() {
        let after = Duration::from_millis(1500);
        assert_eq!(quiet(after, false, 0), after);
        assert_eq!(quiet(after, true, 0), SPEAKING);
        assert_eq!(quiet(Duration::from_secs(9), true, 0), Duration::from_secs(9));
        assert_eq!(quiet(after, false, 1), after * 5);
    }
}
