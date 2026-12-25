//! One background job at work: a turn of its agent through the chat pipeline, in the agent's own session,
//! with the tools, the project and the approval mode of the chat. Its stream is read here (`voice::reading`):
//! each step goes on the board, into the open call and, at the end, into the log of the chat.
use super::{
    super::{agents, sessions::user_of},
    access::refresh,
    hub::chat_log,
    making,
    pipeline::guarded,
    report::{self, Report},
    work::Desk,
};
use crate::{
    handlers::chat::{self, ingest_events::close_question, turn_tools::TurnTools, types::ExternalChatRequest},
    providers::{data_of, sse_lines},
    voice::{
        board::{board, End, Held, Job, Status, Told},
        failure::{constant, from_chat},
        job_tools::{AGENT, DRAFT},
        policy,
        reading::{begun, Reading, Seen},
    },
};
use axum::{extract::State, Json};
use cluaiz_agents::memory::NewEvent;
use cluaiz_cep::{Call, CepError, TaskHandle};
use cluaiz_core::{chat::Turn, prompts, Settings};
use futures::StreamExt;
use serde_json::{json, Value};
use std::{future::Future, sync::{atomic::Ordering, Arc, LazyLock}, time::Duration};
use tokio::sync::{oneshot, Mutex, OwnedMutexGuard};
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
        let mut session = None;
        let work = Box::pin(guarded(async {
            w.prepare((told, started), ready).await?;
            // Its time begins when the jobs before it are over
            session = Some(w.turn_comes(&handle).await?);
            let ended = tokio::time::timeout(w.time, w.work(&handle)).await;
            ended.unwrap_or_else(|_| Err(CepError::timeout("The job took too long")))
        }));
        let ended = tokio::select! {
            ended = work => ended,
            _ = stopped(&handle) => Err(CepError::cancelled()),
        };
        let by_user = handle.is_cancelled();
        // A turn that goes on in a task of its own ends too
        handle.cancel_flag().store(true, Ordering::Release);
        // The next job of the agent finds the conversation closed
        let ended = w.end(ended, by_user).await;
        drop(session);
        ended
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
    /// Makes the agent when it is a new one, and tells that the job is given out
    async fn prepare(&self, (told, started): (Told, NewEvent), ready: oneshot::Sender<()>) -> Result<(), CepError> {
        let job = &self.job;
        let made = match self.make {
            true => {
                let (chat, name, label) = (job.owner.chat.clone(), job.agent.clone(), job.agent_name.clone());
                let (model, user) = (job.model.clone(), user_of(&self.call));
                blocking(move || agents::make_worker(&chat, &name, &label, &model, user)).await?
            }
            false => Ok(()),
        };
        // Also a job that cannot begin is in the log with its end
        report::log(&job.owner.chat, started).await;
        self.tell(told).await;
        made?;
        let _ = ready.send(());
        Ok(())
    }
    /// Waits until the earlier jobs of the agent are over. The lock is on the conversation of the agent
    async fn turn_comes(&self, handle: &TaskHandle) -> Result<OwnedMutexGuard<()>, CepError> {
        while !board().take_up(&self.job.task) {
            if handle.is_cancelled() {
                return Err(CepError::cancelled());
            }
            tokio::time::sleep(LOOK).await;
        }
        // A stopped job is over at once, but its last turn may still be written
        Ok(chat_log(&self.job.session).lock_owned().await)
    }
    /// What the work is done with, when that is something the agent has to call: the function or the tool. A skill
    /// is only read, and a text needs nothing
    async fn needs(&self) -> Option<String> {
        let with = self.job.with.clone();
        let own = [("automations", DRAFT), ("agents", AGENT)].into_iter().find(|(kind, _)| *kind == with);
        if let Some((_, function)) = own {
            return Some(function.to_owned());
        }
        let find = move || cluaiz_agents::ToolSearch::catalog(&[]).into_iter().find(|t| t.name == with && t.category != "skill").map(|t| t.id);
        blocking(find).await.ok().flatten().filter(|_| !self.job.with.is_empty())
    }
    async fn work(&self, handle: &TaskHandle) -> Result<String, CepError> {
        let job = &self.job;
        let (tools, made) = making::functions(&self.desk.ctx, &self.call, &job.owner, &job.model).await;
        let (tools, needs) = (Arc::new(tools), self.needs().await);
        let about = |prompt: &str| needs.as_ref().map(|tool| prompts::render(prompt, &[("tool", tool)]));
        let (mut message, mut note) = (job.message.clone(), about("voice.worker_tool"));
        let mut reminders = Settings::current().voice.tool_reminders;
        loop {
            let (answer, used) = self.turn(handle, message, note.take(), tools.clone()).await?;
            // An agent may say that it looked, or that it did it, and have called nothing
            let Some(again) = about("voice.worker_again").filter(|_| !used) else {
                return made.end(Ok(answer));
            };
            if reminders == 0 {
                return if self.make {
                    Err(CepError::conflict("tool_not_used", "The agent answered without the tool its work needs"))
                } else {
                    // Its answer may stand in its earlier work
                    made.end(Ok(format!("{answer}\n\n(No tool was used in this job.)")))
                };
            }
            reminders -= 1;
            message = again;
        }
    }
    /// One turn of the agent: its answer, and whether it used a tool
    async fn turn(&self, handle: &TaskHandle, message: String, note: Option<String>, tools: Arc<TurnTools>) -> Result<(String, bool), CepError> {
        let (job, chat, user) = (&self.job, self.job.owner.chat.clone(), user_of(&self.call));
        refresh(&self.call, &job.owner, &policy::WORK).await?;
        let name = job.agent.clone();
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
        (request.turn_note, request.turn_tools) = (note, Some(tools));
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
        let used = reading.used();
        Ok((reading.end()?, used))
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
        // One that waited behind another job has asked nothing
        if ended.is_err() && board().begun(&self.job.task) {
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
        "tool_not_used" => "tool_not_used: the work needs a tool and the agent used none, so nothing in its text was looked up or done",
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
        assert!(unfinished("tool_not_used", "I looked it up.").contains("nothing in its text was looked up or done. What it wrote"));
        let full = unfinished("exceed_context_size_error", "");
        assert!(full.contains("serving.ctx_per_slot") && full.ends_with("It wrote nothing."), "{full}");
        let long = format!("start{}end", "क".repeat(5000));
        let told = unfinished("busy", &long);
        assert!(told.starts_with("Reason: busy.") && told.ends_with("end") && !told.contains("start"));
    }
}
