//! One background job at work: a turn of its agent through the chat pipeline, in the agent's own session,
//! with the tools, the project and the approval mode of the chat. Its stream is read here (`voice::reading`):
//! each step goes on the board, into the open call and, at the end, into the log of the chat.
use super::{
    super::{agents, sessions::user_of},
    access::refresh,
    making,
    pipeline::guarded,
    report::{self, Report},
    work::Desk,
};
use crate::{
    handlers::chat::{self, ingest_events::close_question, types::ExternalChatRequest},
    providers::{data_of, sse_lines},
    voice::{
        board::{board, End, Held, Job, Status, Told},
        failure::{constant, from_chat},
        policy,
        reading::{begun, Reading, Seen},
    },
};
use axum::{extract::State, Json};
use cluaiz_agents::memory::NewEvent;
use cluaiz_cep::{Call, CepError, TaskHandle};
use cluaiz_core::chat::Turn;
use futures::StreamExt;
use serde_json::{json, Value};
use std::{future::Future, sync::{atomic::Ordering, Arc, LazyLock}, time::Duration};
use tokio::sync::{oneshot, Mutex};
/// A stopped job may end its turn in order for this long
const GRACE: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_millis(50);
/// One job at a time reads its first prompt, so that the talk gets its turn between two of them
static BEGINS: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Default::default);
/// The longest a job lets the call finish its answer first
const POLITE: Duration = Duration::from_secs(20);
/// An error answer of the chat
const ERROR: usize = 1 << 20;
/// The end of a text that a failed job wrote, for the report of it
const WRITTEN: usize = 4000;

pub(super) struct Work {
    pub desk: Desk,
    pub call: Call,
    /// Its `task` is filled in by `run`
    pub job: Job,
    /// The agent is made for this job
    pub make: bool,
    /// Its model runs on this machine
    pub installed: bool,
    pub mode: Option<String>,
    /// The most the job may take
    pub time: Duration,
}
/// The job is on the board when this returns. `ready`: its session is there
pub(super) fn run(mut w: Work, handle: TaskHandle, ready: oneshot::Sender<()>) -> impl Future<Output = Result<Value, CepError>> + Send {
    w.job.task = handle.id().to_owned();
    let (told, started) = board().start(w.job.clone());
    let held = Held(w.job.task.clone());
    async move {
        let _held = held;
        // On the heap: a whole chat turn is large, and a job is passed on through several functions
        let work = Box::pin(guarded(w.work(&handle, (told, started), ready)));
        let ended = tokio::select! {
            ended = tokio::time::timeout(w.time, work) => {
                ended.unwrap_or_else(|_| Err(CepError::timeout("The job took too long")))
            }
            _ = stopped(&handle) => Err(CepError::cancelled()),
        };
        let by_user = handle.is_cancelled();
        // A turn that goes on in a task of its own ends too
        handle.cancel_flag().store(true, Ordering::Release);
        w.end(ended, by_user).await
    }
}
async fn stopped(handle: &TaskHandle) {
    while !handle.is_cancelled() {
        tokio::time::sleep(LOOK).await;
    }
    tokio::time::sleep(GRACE).await;
}
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, CepError> {
    tokio::task::spawn_blocking(work).await.map_err(|_| CepError::internal("work.start"))
}
impl Work {
    async fn tell(&self, told: Told) {
        report::tell(&self.desk.hub, &self.job.owner, told).await;
    }
    async fn work(&self, handle: &TaskHandle, (told, started): (Told, NewEvent), ready: oneshot::Sender<()>) -> Result<String, CepError> {
        let (job, chat, user) = (&self.job, self.job.owner.chat.clone(), user_of(&self.call));
        let made = match self.make {
            true => {
                let (chat, name, label) = (chat.clone(), job.agent.clone(), job.agent_name.clone());
                let (model, user) = (job.model.clone(), user.clone());
                blocking(move || agents::make_worker(&chat, &name, &label, &model, user)).await?
            }
            false => Ok(()),
        };
        // Also a job that cannot begin is in the log with its end
        report::log(&job.owner.chat, started).await;
        self.tell(told).await;
        made?;
        let _ = ready.send(());
        refresh(&self.call, &job.owner, &policy::WORK).await?;
        let (name, message) = (job.agent.clone(), job.message.clone());
        let (_, mut body) = blocking(move || agents::ask(&chat, &name, &message)).await??;
        body["stream"] = json!(true);
        body["model"] = json!(job.model);
        body["project_id"] = json!(job.owner.project);
        body["approval_mode"] = json!(self.mode);
        let mut request: ExternalChatRequest = serde_json::from_value(body).map_err(|_| CepError::internal("work.start"))?;
        request.caller_user = Some(user);
        // `refresh` has checked the chat; the session of its agent is opened by the same users
        request.turn_cancel = Some(handle.cancel_flag());
        request.turn = Turn::Job;
        let (tools, made) = making::functions(&self.desk.ctx, &self.call, &job.owner, &job.model).await;
        request.turn_tools = Some(Arc::new(tools));
        let mut begins = None;
        if self.installed {
            begins = Some(BEGINS.clone().lock_owned().await);
            self.let_talk().await;
        }
        let response = Box::pin(chat::chat_completions(State(self.desk.ctx.state.clone()), Json(request))).await;
        let status = response.status();
        if !status.is_success() {
            let bytes = axum::body::to_bytes(response.into_body(), ERROR).await.unwrap_or_default();
            return Err(from_chat(status.as_u16(), &serde_json::from_slice(&bytes).unwrap_or_default()));
        }
        let mut stream = response.into_body().into_data_stream();
        let (mut pending, mut reading) = (Vec::new(), Reading::default());
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| CepError::unavailable("worker_failed", "The answer broke off"))?;
            for line in sse_lines(&mut pending, &chunk) {
                if let Some(chunk) = data_of(&line).and_then(|data| serde_json::from_str(data).ok()) {
                    begins = begins.filter(|_| !begun(&chunk));
                    self.see(reading.read(&chunk)).await;
                }
            }
        }
        made.end(reading.end())
    }
    /// An installed model reads the long prompt of a job while every other slot waits. The answer that gives the
    /// job out would stop in its first word for that time, so it is spoken first
    async fn let_talk(&self) {
        let began = tokio::time::Instant::now();
        while began.elapsed() < POLITE {
            let talks = self.desk.hub.lock().await.as_mut().and_then(|pool| pool.lane_of(&self.job.owner)).is_some_and(|v| v.turn.is_some() || v.hearing.is_some());
            if !talks {
                return;
            }
            tokio::time::sleep(LOOK).await;
        }
    }
    async fn see(&self, seen: Seen) {
        let task = &self.job.task;
        match seen {
            Seen::Nothing => {}
            Seen::Wrote(text) => board().wrote(task, &text),
            Seen::Step { tool, text } => {
                let told = board().step(task, &tool, &text);
                self.tell(told).await;
            }
            Seen::Asks(ask) => {
                let told = board().asks(task, &ask);
                if told.is_some() {
                    self.tell(told).await;
                    report::add(self.asks(&ask)).await;
                }
            }
            Seen::Runs => self.answered(None).await,
            Seen::Over { status, why } => {
                self.answered(why.as_deref()).await;
                board().stepped(task, status);
            }
        }
    }
    /// The approval the job waited for is decided, so nobody needs to hear of it any more
    async fn answered(&self, why: Option<&str>) {
        let (waited, told) = {
            let mut board = board();
            (board.waits_for(&self.job.task), board.answered(&self.job.task, why))
        };
        if told.is_some() {
            report::drop_queued(&self.desk.hub, &self.job.owner, |r| r.approval.is_some() && r.approval == waited).await;
            self.tell(told).await;
        }
    }
    fn report(&self, status: Status, text: String) -> Report {
        Report::new(self.desk.clone(), self.call.clone(), self.job.clone(), status, text)
    }
    fn asks(&self, ask: &Value) -> Report {
        let tool = ask["tool_name"].as_str().unwrap_or("tool");
        let text = format!("{tool}: {}", ask["parameters"]);
        let mut report = self.report(Status::InputRequired, text);
        report.approval = ask["request_id"].as_str().map(str::to_owned);
        report
    }
    /// Tells the end of the job, unless `work.cancel` has told it
    async fn end(self, ended: Result<String, CepError>, by_user: bool) -> Result<Value, CepError> {
        let written = board().written(&self.job.task);
        if ended.is_err() {
            let (session, text, model) = (self.job.session.clone(), written.clone(), self.job.model.clone());
            let _ = blocking(move || close_question(&session, &text, &model)).await;
        }
        let end = match &ended {
            Ok(text) => End::Done(text.clone()),
            Err(_) if by_user => End::Stopped,
            Err(e) => End::Failed(constant(e)),
        };
        let told = board().end(&self.job.task, end);
        let Some((kind, told, kept)) = told else {
            return ended.map(|text| json!({ "answer": text }));
        };
        report::log(&self.job.owner.chat, kept).await;
        self.tell(Some((kind, told))).await;
        let heard = match &ended {
            Ok(text) => Some(self.report(Status::Completed, text.clone())),
            Err(_) if by_user => None,
            Err(e) => Some(self.report(Status::Failed, unfinished(constant(e), &written))),
        };
        if let Some(report) = heard {
            // Without a call the result waits until no turn of the chat is at work: the job is over before
            tokio::spawn(report::add(report));
        }
        ended.map(|text| json!({ "answer": text }))
    }
}
/// What is known of a job that failed: the reason, and the end of what it wrote
fn unfinished(reason: &str, written: &str) -> String {
    // Its text may still say that all is well
    let reason = match reason {
        "nothing_made" => "nothing_made: nothing was made or saved, whatever its text says",
        // The user can only help when they learn what is too small
        "exceed_context_size_error" => "exceed_context_size_error: the task with the instructions and tools of a job is longer than the context one slot of the model has. It works again with more context for each slot (setting serving.ctx_per_slot) or with a shorter task",
        reason => reason,
    };
    let from = written.char_indices().rev().nth(WRITTEN - 1).map_or(0, |(at, _)| at);
    match written[from..].trim() {
        "" => format!("Reason: {reason}. It wrote nothing."),
        text => format!("Reason: {reason}. What it wrote until then:\n\n{text}"),
    }
}

#[cfg(test)]
mod tests {
    use super::unfinished;

    #[test]
    fn a_failed_job_tells_its_reason_and_the_end_of_its_text() {
        assert_eq!(unfinished("deadline", " \n"), "Reason: deadline. It wrote nothing.");
        assert!(unfinished("nothing_made", "I saved it.").starts_with("Reason: nothing_made: nothing was made or saved"));
        let full = unfinished("exceed_context_size_error", "");
        assert!(full.contains("serving.ctx_per_slot") && full.ends_with("It wrote nothing."), "{full}");
        let long = format!("start{}end", "क".repeat(5000));
        let told = unfinished("busy", &long);
        assert!(told.starts_with("Reason: busy.") && told.ends_with("end") && !told.contains("start"));
    }
}
