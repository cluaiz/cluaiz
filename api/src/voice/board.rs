//! What is known of the background jobs while the Engine runs: their steps, the text written so far, an
//! approval they wait for, and how they ended. The log of the chat keeps the start and the end (`STARTED`,
//! `ENDED`), so a list is complete after a restart too (`listed`).
use super::{failure::again, names::Known, session::Owner};
use cluaiz_agents::memory::{Event, NewEvent};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex, MutexGuard},
};
/// The events of a job in the log of its chat
pub const STARTED: &str = "job.started";
pub const ENDED: &str = "job.ended";
/// Ended jobs kept here; the log has all of them
const KEPT: usize = 256;
/// Characters of a text in an event or a list
const SHORT: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Working,
    InputRequired,
    Completed,
    Failed,
    Cancelled,
}
impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Working => "working",
            Status::InputRequired => "input_required",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }
    pub fn over(self) -> bool {
        !matches!(self, Status::Working | Status::InputRequired)
    }
}
/// What stays the same for one job
#[derive(Clone)]
pub struct Job {
    pub owner: Owner,
    pub task: String,
    pub title: String,
    /// The technical ID of the agent
    pub agent: String,
    /// Its readable name, unique in the chat
    pub agent_name: String,
    /// The user it works for
    pub user: String,
    /// What the work is done with, the choice `with` of `start_job`: the kind of work. Empty: not known
    pub with: String,
    /// The session of the job, inside the chat
    pub session: String,
    pub model: String,
    /// What is to be done
    pub message: String,
}
struct Step {
    tool: String,
    text: String,
    status: &'static str,
}
struct Entry {
    job: Job,
    /// The order in which the jobs were given out
    number: u64,
    /// Its agent is at it. Until then an earlier job of the same agent comes first
    begun: bool,
    status: Status,
    created: String,
    ended: Option<String>,
    steps: Vec<Step>,
    /// Text of the answer until now
    written: String,
    approval: Option<Value>,
    reason: Option<&'static str>,
    result: Option<String>,
}
/// An agent as the voice of a call sees it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colleague {
    pub agent: String,
    pub name: String,
    /// The kinds of work it has done
    pub with: Vec<String>,
    /// Its jobs that are not over
    pub open: usize,
    /// What it did, the last job first
    pub titles: Vec<String>,
}
/// How a job ended
pub enum End {
    Done(String),
    Failed(&'static str),
    Stopped,
}
#[derive(Default)]
pub struct Board {
    jobs: HashMap<String, Entry>,
    /// Jobs given out until now
    given: u64,
}
static BOARD: LazyLock<Mutex<Board>> = LazyLock::new(Default::default);
pub fn board() -> MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|e| e.into_inner())
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
/// The beginning of `text` in one line
pub fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(SHORT) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line,
    }
}
fn words(text: &str) -> HashSet<String> {
    let bare = |word: &str| word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    text.split_whitespace().map(bare).filter(|word| !word.is_empty()).collect()
}
impl Job {
    /// The fields every event of a job has
    pub fn event(&self, text: &str) -> Value {
        json!({"task_id":self.task,"title":self.title,"agent":self.agent,"agent_name":self.agent_name,
            "session_id":self.session,"text":short(text)})
    }
}
/// Ends a job on the board when its work is dropped before its end, which only the task store does: at its
/// time limit. After any other end it changes nothing
pub struct Held(pub String);
impl Drop for Held {
    fn drop(&mut self) {
        board().end(&self.0, End::Failed("deadline"));
    }
}
impl Entry {
    fn event(&self, text: &str) -> Value {
        self.job.event(text)
    }
    fn view(&self) -> Value {
        let mut view = self.event(match (&self.result, self.steps.last()) {
            (Some(result), _) => result,
            (None, Some(step)) => &step.text,
            _ => &self.job.message,
        });
        let more = json!({"model":self.job.model,"status":self.status.name(),"step":self.steps.len(),
            "created_at":self.created,"ended_at":self.ended,"reason":self.reason,"result":self.result,
            "approval":self.approval,"with":with(&self.job.with),"queued":!self.begun && !self.status.over()});
        join(&mut view, more);
        view
    }
}
fn with(kind: &str) -> Value {
    if kind.is_empty() { Value::Null } else { json!(kind) }
}
fn join(to: &mut Value, more: Value) {
    if let (Some(to), Value::Object(more)) = (to.as_object_mut(), more) {
        to.extend(more);
    }
}
/// What one change of a job tells the client: the type of the event and its data. `None`: the job is over
/// or unknown, so nothing is told
pub type Told = Option<(&'static str, Value)>;
impl Board {
    fn open(&mut self, task: &str) -> Option<&mut Entry> {
        self.jobs.get_mut(task).filter(|e| !e.status.over())
    }
    /// The job, and the event for the log of its chat
    pub fn start(&mut self, job: Job) -> (Told, NewEvent) {
        while self.jobs.len() >= KEPT {
            let over = self.jobs.iter().filter(|(_, e)| e.status.over());
            let Some(oldest) = over.min_by_key(|(_, e)| e.ended.clone()).map(|(id, _)| id.clone()) else {
                break;
            };
            self.jobs.remove(&oldest);
        }
        self.given += 1;
        let entry = Entry {
            job,
            number: self.given,
            begun: false,
            status: Status::Working,
            created: now(),
            ended: None,
            steps: Vec::new(),
            written: String::new(),
            approval: None,
            reason: None,
            result: None,
        };
        let mut told = entry.event(&entry.job.message);
        told["model"] = json!(entry.job.model);
        let mut kept = told.clone();
        // The whole task; a long one is kept as a blob, as the text of a message
        kept["text"] = json!(entry.job.message);
        kept["created_at"] = json!(entry.created);
        kept["user"] = json!(entry.job.user);
        kept["with"] = with(&entry.job.with);
        self.jobs.insert(entry.job.task.clone(), entry);
        (Some(("job.started", told)), NewEvent::new(STARTED, kept))
    }
    pub fn wrote(&mut self, task: &str, text: &str) {
        if let Some(e) = self.open(task) {
            e.written.push_str(text);
        }
    }
    pub fn step(&mut self, task: &str, tool: &str, text: &str) -> Told {
        let e = self.open(task)?;
        e.steps.push(Step { tool: tool.to_owned(), text: short(text), status: "running" });
        let mut told = e.event(text);
        join(&mut told, json!({"tool":tool,"step":e.steps.len()}));
        Some(("job.step", told))
    }
    pub fn stepped(&mut self, task: &str, status: &'static str) {
        if let Some(step) = self.open(task).and_then(|e| e.steps.last_mut()) {
            step.status = status;
        }
    }
    /// `ask` is the `permission_request` of the chat
    pub fn asks(&mut self, task: &str, ask: &Value) -> Told {
        let e = self.open(task)?;
        let approval = json!({"approval_id":ask["request_id"],"tool":ask["tool_name"],"category":ask["category"],
            "capabilities":ask["capabilities"],"parameters":ask["parameters"],"timeout_seconds":ask["timeout_seconds"]});
        e.status = Status::InputRequired;
        e.approval = Some(approval.clone());
        let mut told = e.event(&e.steps.last().map(|s| s.text.clone()).unwrap_or_default());
        join(&mut told, approval);
        Some(("job.approval", told))
    }
    /// The approval was given, refused (`why`) or not answered
    pub fn answered(&mut self, task: &str, why: Option<&str>) -> Told {
        let e = self.open(task)?;
        let approval = e.approval.take()?;
        e.status = Status::Working;
        let mut told = e.event(why.unwrap_or_default());
        join(&mut told, json!({"approval_id":approval["approval_id"],"approved":why.is_none()}));
        Some(("job.approval_done", told))
    }
    /// Everything the job wrote until now, also after it failed
    pub fn written(&self, task: &str) -> String {
        self.jobs.get(task).map(|e| e.written.clone()).unwrap_or_default()
    }
    /// The approval a job waits for
    pub fn waits_for(&self, task: &str) -> Option<String> {
        let approval = self.jobs.get(task)?.approval.as_ref()?;
        approval["approval_id"].as_str().map(str::to_owned)
    }
    /// Only the first end of a job counts. Also the event for the log of its chat
    pub fn end(&mut self, task: &str, end: End) -> Option<(&'static str, Value, NewEvent)> {
        let e = self.open(task)?;
        let ended = now();
        (e.approval, e.ended) = (None, Some(ended.clone()));
        let (kind, mut told, whole) = match end {
            End::Done(result) => {
                e.status = Status::Completed;
                e.result = Some(result.clone());
                ("job.done", e.event(&result), result)
            }
            End::Failed(reason) => {
                e.status = Status::Failed;
                e.reason = Some(reason);
                let mut told = e.event("");
                join(&mut told, json!({"reason":reason,"retryable":again(reason)}));
                ("job.failed", told, String::new())
            }
            End::Stopped => {
                e.status = Status::Cancelled;
                ("job.stopped", e.event(""), String::new())
            }
        };
        let kept = json!({"task_id":task,"status":e.status.name(),"reason":e.reason,"step":e.steps.len(),
            "text":whole,"ended_at":ended});
        told["task_id"] = json!(task);
        Some((kind, told, NewEvent::new(ENDED, kept)))
    }
    pub fn job(&self, task: &str) -> Option<(Job, Status)> {
        self.jobs.get(task).map(|e| (e.job.clone(), e.status))
    }
    /// A job that still runs in `session`: one agent does one job at a time
    pub fn busy(&self, session: &str) -> bool {
        self.ahead(session) > 0
    }
    /// How many open jobs the agent of `session` has
    pub fn ahead(&self, session: &str) -> usize {
        self.jobs.values().filter(|e| e.job.session == session && !e.status.over()).count()
    }
    /// The agent takes up this job, unless an earlier one of it is still open. Tells whether it did
    pub fn take_up(&mut self, task: &str) -> bool {
        let Some(e) = self.jobs.get(task) else { return true };
        let (session, number) = (&e.job.session, e.number);
        let earlier = self.jobs.values().any(|o| o.job.session == *session && o.number < number && !o.status.over());
        if let Some(e) = self.jobs.get_mut(task).filter(|_| !earlier) {
            e.begun = true;
        }
        !earlier
    }
    /// The agent has been at this job
    pub fn begun(&self, task: &str) -> bool {
        self.jobs.get(task).is_some_and(|e| e.begun)
    }
    /// Whether an open job of the chat is at this work already, and `said` brings nothing new to it. A small
    /// model that is asked how far a job is gives the same work out again. Words are compared, not understood:
    /// half of the task is in the job, and none of the words the user has just said is new in the task. `but` are
    /// jobs that do not count: the two halves of one wish may be alike
    pub fn does(&self, chat: &str, said: &str, task: &str, but: &[String]) -> bool {
        let (said, task) = (words(said), words(task));
        self.jobs.values().filter(|e| e.job.owner.chat == chat && !e.status.over() && !but.contains(&e.job.task)).any(|e| {
            let known = words(&format!("{} {}", e.job.title, e.job.message));
            let new: Vec<_> = task.difference(&known).collect();
            !task.is_empty() && new.len() * 2 <= task.len() && !new.iter().any(|word| said.contains(*word))
        })
    }
    /// The agents that have done a job in the chat, from its log and from the running jobs
    pub fn agents(&self, chat: &str, user: &str, log: &[Event]) -> Vec<Known> {
        let mut known: HashMap<String, Known> = HashMap::new();
        for event in log.iter().filter(|e| e.kind == STARTED) {
            if let (Some(agent), Some(name)) = (event.str("agent"), event.str("agent_name")) {
                let mine = event.str("user") == Some(user);
                let one = known.entry(agent.to_owned()).or_insert_with(|| Known::new(name, agent));
                (one.name, one.mine) = (name.to_owned(), mine);
                one.did(event.str("with").unwrap_or_default());
            }
        }
        // One that has just started may not be in the log yet
        for Entry { job, status, .. } in self.jobs.values().filter(|e| e.job.owner.chat == chat) {
            let one = known.entry(job.agent.clone()).or_insert_with(|| Known { mine: job.user == user, ..Known::new(&job.agent_name, &job.agent) });
            if !status.over() {
                (one.name, one.mine, one.busy) = (job.agent_name.clone(), job.user == user, true);
            }
            one.did(&job.with);
        }
        known.into_values().collect()
    }
    /// The agents of the chat that work for `user`, the last one first: ID, name, kinds of work, jobs still open and
    /// the titles of what they did. From memory
    pub fn colleagues(&self, chat: &str, user: &str) -> Vec<Colleague> {
        let mut mine: Vec<_> = self.jobs.values().filter(|e| e.job.owner.chat == chat && e.job.user == user).collect();
        mine.sort_by_key(|e| std::cmp::Reverse(e.number));
        let mut list: Vec<Colleague> = Vec::new();
        for Entry { job, status, .. } in mine {
            let at = list.iter().position(|c| c.agent == job.agent).unwrap_or_else(|| {
                list.push(Colleague { agent: job.agent.clone(), name: job.agent_name.clone(), ..Default::default() });
                list.len() - 1
            });
            let one = &mut list[at];
            if !job.with.is_empty() && !one.with.contains(&job.with) {
                one.with.push(job.with.clone());
            }
            one.open += usize::from(!status.over());
            one.titles.push(job.title.clone());
        }
        list
    }
    /// The answer a running job writes in `session`, as a message that is not in the log yet
    pub fn live(&self, session: &str) -> Option<Value> {
        // The ones behind it have not begun
        let e = self.jobs.values().filter(|e| e.job.session == session && !e.status.over()).min_by_key(|e| e.number)?;
        let steps: Vec<_> = e.steps.iter().map(|s| json!({"tool":s.tool,"text":s.text,"status":s.status})).collect();
        Some(json!({"id":format!("live:{}", e.job.task),"sender":"assistant","text":e.written,"running":true,"steps":steps}))
    }
    /// The jobs of a chat, newest first. `log` holds the texts of blobs (`with_blob_texts`)
    pub fn listed(&self, chat: &str, log: &[Event]) -> Vec<Value> {
        let mut jobs: HashMap<&str, Value> = HashMap::new();
        for event in log {
            let Some(task) = event.str("task_id") else { continue };
            let field = |name: &str| event.data.get(name).cloned().unwrap_or(Value::Null);
            match event.kind.as_str() {
                STARTED => {
                    let mut view = json!({"task_id":task,"text":short(event.str("text").unwrap_or_default()),
                        "status":Status::Failed.name(),"reason":"engine_restarted","step":0,"ended_at":null,
                        "result":null,"approval":null,"queued":false});
                    for name in ["title", "agent", "agent_name", "session_id", "model", "created_at", "with"] {
                        view[name] = field(name);
                    }
                    jobs.insert(task, view);
                }
                ENDED => {
                    let Some(view) = jobs.get_mut(task) else { continue };
                    for name in ["status", "reason", "step", "ended_at"] {
                        view[name] = field(name);
                    }
                    if view["status"] == Status::Completed.name() {
                        view["result"] = field("text");
                        view["text"] = json!(short(event.str("text").unwrap_or_default()));
                    }
                }
                _ => {}
            }
        }
        let mine = self.jobs.iter().filter(|(_, e)| e.job.owner.chat == chat);
        jobs.extend(mine.map(|(task, e)| (task.as_str(), e.view())));
        let mut list: Vec<Value> = jobs.into_values().collect();
        let at = |v: &Value| v["created_at"].as_str().unwrap_or_default().to_owned();
        list.sort_by_key(|v| std::cmp::Reverse(at(v)));
        list
    }
}
