//! `work.*`: background jobs of a chat. A job is a turn of an agent of the chat, with the tools of the chat
//! (`worker`); `voice::jobs` keeps it, `voice::policy::Room` decides whether it may start, and
//! `voice::board` knows its steps. The voice of a call starts jobs through the same functions (`hands`).
use super::{
    super::{agents, sessions::user_of},
    access::*,
    hub::Hub,
    models::approval_mode,
    report, worker,
};
use crate::{
    cep::CallCtx,
    voice::{
        board::{board, short, End, Job},
        jobs::{answer, cancel, Jobs, Request},
        names::{choose, colleague, Chosen},
        policy::{self, Room},
        requests::Requests,
        session::Owner,
    },
};
use cluaiz_agents::memory::{agents::{agent_session, AgentDef}, store_for, Event};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use cluaiz_core::Settings;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::sync::{oneshot, Mutex};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Start {
    /// The chat the job belongs to
    session_id: String,
    /// The project of that chat, when it has one
    project_id: Option<String>,
    /// A new ID for each job. The same request again returns the first job
    request_id: String,
    /// What is to be done, up to 32768 bytes
    message: String,
    /// A name for the job, up to 200 characters. Without it: the beginning of the message
    title: Option<String>,
    /// The ID of an agent of this chat (`agents.set`, or `agent` of an earlier job), which goes on with its
    /// conversation
    agent: Option<String>,
    /// Instead of `agent`: a readable name for its role, up to 60 characters. The same name again is the same
    /// agent; while that one works, a second one gets the next number. Without both, a new agent has the title
    /// as its name
    agent_name: Option<String>,
    /// The chat model. Without it: the agent's own, that of your open call on this chat, or the Engine's
    model: Option<String>,
    /// `full_access`, `sandboxed` or `strict`. Without it: that of your open call, or the Engine's own
    approval_mode: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Task {
    /// The chat the job belongs to
    session_id: String,
    /// The project of that chat, when it has one
    project_id: Option<String>,
    /// From `work.start`
    task_id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    /// The chat
    session_id: String,
    /// The project of that chat, when it has one
    project_id: Option<String>,
}
/// Made at the first job: the task store belongs to the registry's engine
pub(super) type Shared = Arc<Mutex<Option<Jobs>>>;
/// What starting, telling and stopping a job needs
#[derive(Clone)]
pub(super) struct Desk {
    pub hub: Hub,
    pub jobs: Shared,
    pub ctx: CallCtx,
}
/// One new job
pub(super) struct Ask {
    pub owner: Owner,
    pub request_id: String,
    pub digest: [u8; 32],
    pub message: String,
    pub title: Option<String>,
    pub agent: Option<String>,
    pub agent_name: Option<String>,
    pub model: Option<String>,
    pub approval_mode: Option<String>,
    /// The voice of a call gives it out
    pub spoken: Option<Spoken>,
}
/// What the voice says of a job besides
pub(super) struct Spoken {
    /// The kind of work: the choice `with` of `start_job`
    pub with: String,
    /// The agent it names, by its ID
    pub agent: Option<String>,
}

async fn allowed(call: &Call, chat: &str, project: &Option<String>) -> Result<Owner, CepError> {
    if call.principal.roots.is_some() {
        return Err(CepError::forbidden("roots"));
    }
    let o = owner(call, chat, &policy::WORK).await?;
    if &o.project != project {
        return Err(invalid("project_id", "Not the project of this chat"));
    }
    Ok(o)
}
/// Who does a job
struct Worker {
    /// Its technical ID, a path in the chat
    path: String,
    name: String,
    /// The model it has of its own
    model: Option<String>,
    /// It is made for this job
    make: bool,
}
/// Finds the agent a job is for, or a name for a new one
async fn worker_of(a: &Ask, user: String, title: &str) -> Result<Worker, CepError> {
    let (chat, title) = (a.owner.chat.clone(), title.to_owned());
    let (agent, named) = (a.agent.clone(), a.agent_name.clone());
    // From the voice of a call: the agent it names, the kind of work, and how many agents may do that
    let spoken = a.spoken.as_ref().map(|s| (s.agent.clone().unwrap_or_default(), s.with.clone(), Settings::current().voice.agents_per_kind));
    let read = tokio::task::spawn_blocking(move || {
        let made = |def: &AgentDef| def.role.as_deref() == Some(agents::JOB_ROLE);
        let own = |def: AgentDef, path: String| {
            let made = made(&def);
            let name = if made && !def.description.is_empty() { def.description } else { def.name };
            let model = def.model.filter(|m| !made && !m.trim().is_empty() && m != "auto");
            Worker { path, name, model, make: false }
        };
        if let Some(path) = agent {
            agents::check_path(&path)?;
            return Ok(own(agents::known(&chat, &path)?, path));
        }
        let all = agents::all(&chat)?;
        let wanted = named.as_deref().unwrap_or(&title);
        let id = spoken.as_ref().map_or("", |(id, ..)| id.as_str());
        if named.is_some() {
            let is_it = |def: &&AgentDef| !made(def) && [wanted, id].iter().any(|name| def.name.to_lowercase() == name.to_lowercase());
            if let Some(def) = all.iter().find(is_it) {
                return Ok(own(def.clone(), def.name.clone()));
            }
        }
        let events = log_of(&chat)?;
        let mut known = board().agents(&chat, &user, &events);
        // One that was deleted leaves its name free
        known.retain(|k| k.busy || all.iter().any(|def| def.name == k.agent));
        // A call has one agent for each kind of work, whatever name the model gives this time
        let same = spoken.as_ref().and_then(|(id, with, most)| colleague(&[id, named.as_deref().unwrap_or_default()], with, &known, *most));
        let Chosen { name, agent } = same.unwrap_or_else(|| choose(wanted, &known, named.is_none()));
        let make = agent.is_none();
        let path = agent.unwrap_or_else(|| format!("job-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
        Ok(Worker { path, name, model: None, make })
    });
    read.await.map_err(|_| CepError::internal("work.start"))?
}
/// The log of a chat, with the texts it keeps as blobs
fn log_of(chat: &str) -> Result<Vec<Event>, CepError> {
    let store = store_for(chat);
    let log = store.read_shared(chat).map_err(|_| CepError::internal("work.list"))?;
    Ok(crate::handlers::chat::ingest_events::with_blob_texts(store.as_ref(), chat, &log.events).into_owned())
}
/// The view of a started job, with its name and the session it works in
fn named(mut view: Value) -> Value {
    if let Some((job, _)) = view["task_id"].as_str().and_then(|task| board().job(task)) {
        for name in ["title", "agent", "agent_name", "session_id"] {
            view[name] = job.event("")[name].clone();
        }
    }
    view
}
/// Whether the voice of a chat has anything to do with jobs, or why not: with one slot an installed model cannot
/// start one. Still open to it are the jobs the chat has, and its agents with a provider's model
pub(super) async fn room(chat: &str, cloud: bool) -> Result<(), CepError> {
    let slots = policy::background(Settings::current().serving.slots);
    if cloud || slots.is_ok() || !board().listed(chat, &[]).is_empty() {
        return Ok(());
    }
    let chat = chat.to_owned();
    let away = |def: &AgentDef| def.role.as_deref() != Some(agents::JOB_ROLE) && crate::providers::target_for_model(def.model.as_deref()).is_some();
    let read = tokio::task::spawn_blocking(move || agents::all(&chat).is_ok_and(|all| all.iter().any(away)));
    if read.await.unwrap_or(false) { Ok(()) } else { slots }
}
/// Starts a job and returns at once. The caller has checked that `call` may work in the chat (`policy::WORK`)
pub(super) async fn begin(desk: &Desk, call: &Call, a: Ask) -> Result<Value, CepError> {
    if a.request_id.trim().is_empty() || a.request_id.len() > 128 {
        return Err(invalid("request_id", "1 to 128 characters"));
    }
    if a.message.trim().is_empty() || a.message.len() > 32768 {
        return Err(invalid("message", "1 to 32768 bytes"));
    }
    if a.title.as_ref().is_some_and(|t| t.chars().count() > 200) {
        return Err(invalid("title", "At most 200 characters"));
    }
    let agent_name = a.agent_name.as_ref().map(|n| n.trim());
    if agent_name.is_some_and(|n| n.is_empty() || n.chars().count() > 60) {
        return Err(invalid("agent_name", "1 to 60 characters"));
    }
    if a.agent.is_some() && agent_name.is_some() {
        return Err(invalid("agent_name", "Send it or `agent`, not both"));
    }
    approval_mode("approval_mode", a.approval_mode.as_deref())?;
    let settings = Settings::current();
    let limits = &settings.voice;
    let keep = Duration::from_secs(limits.remember_jobs_seconds);
    let (all, own) = (limits.remembered_jobs, limits.remembered_jobs_per_user);
    // Held until the job is started, so two requests cannot take the same free slot
    let mut lock = desk.jobs.lock().await;
    let tasks = &call.shared.tasks;
    let jobs = lock.get_or_insert_with(|| Jobs::new(tasks.clone(), Requests::new(all, own, keep)));
    jobs.recent().set_limits(all, own, keep);
    let (id, digest) = (a.request_id.as_str(), a.digest);
    let request = Request { owner: &a.owner, id, digest };
    if let Some(first) = jobs.repeated(&request)? {
        return Ok(named(first));
    }
    let title = a.title.as_deref().map(short).filter(|t| !t.is_empty()).unwrap_or_else(|| short(&a.message));
    let user = user_of(call);
    let who = worker_of(&a, user.clone(), &title).await?;
    let (in_use, of_call) = match desk.hub.lock().await.as_mut() {
        Some(pool) => (pool.chat_models(), pool.settings_of(&a.owner)),
        None => (Vec::new(), None),
    };
    let (call_model, call_mode) = of_call.unzip();
    let model = a.model.filter(|m| !m.trim().is_empty()).or(who.model).or(call_model);
    let model = model.or_else(|| cluaiz_security::PermissionSchema::load().get_active_chat_model());
    let model = model.ok_or_else(|| CepError::conflict("model_required", "No chat model is chosen. Name one"))?;
    let cloud = crate::providers::target_for_model(Some(&model)).is_some();
    if !cloud {
        agents::installed(&model)?;
    }
    let session = agent_session(&a.owner.chat, &who.path);
    // A follow-up from a call waits until the agent is ready; it has the whole conversation then
    let ahead = board().ahead(&session);
    if ahead > 0 && a.spoken.is_none() {
        return Err(CepError::conflict("agent_busy", "This agent works on another job. Wait for it, or start one without an agent"));
    }
    let work = worker::Work {
        desk: desk.clone(),
        call: call.clone(),
        job: Job {
            owner: a.owner.clone(),
            task: String::new(),
            title,
            agent: who.path,
            agent_name: who.name,
            user,
            with: a.spoken.map(|s| s.with).unwrap_or_default(),
            session: session.clone(),
            model: model.clone(),
            message: a.message,
        },
        make: who.make,
        installed: !cloud,
        mode: a.approval_mode.or(call_mode.flatten()),
        time: Duration::from_secs(limits.job_seconds),
    };
    let room = Room {
        slots: settings.serving.slots,
        model: (!cloud).then_some(model),
        in_use,
        per_user: limits.max_jobs_per_user,
        session,
    };
    // The jobs before it may take their whole time
    let time = work.time * (ahead as u32 + 1);
    let (ready, begun) = oneshot::channel();
    let view = jobs.start(&request, room, time, move |handle| worker::run(work, handle, ready))?;
    drop(lock);
    // Its session can be read when the caller has the answer. An error here is the end of the job
    let _ = begun.await;
    Ok(named(view))
}
/// Stops a job. The answer does not wait until its model has stopped
pub(super) async fn stop(desk: &Desk, call: &Call, owner: &Owner, task: &str) -> Result<Value, CepError> {
    let view = cancel(&call.shared.tasks, owner, task)?;
    let (waits, ended) = {
        let mut board = board();
        (board.waits_for(task), board.end(task, End::Stopped))
    };
    if let Some(approval) = waits {
        call.shared.approvals.forget(&approval);
    }
    if let Some((kind, told, kept)) = ended {
        report::drop_queued(&desk.hub, owner, |r| r.job.task == task).await;
        report::log(&owner.chat, kept).await;
        report::tell(&desk.hub, owner, Some((kind, told))).await;
    }
    Ok(view)
}
/// The jobs of the chat, newest first
pub(super) async fn list(chat: &str) -> Result<Vec<Value>, CepError> {
    let chat = chat.to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let events = log_of(&chat)?;
        Ok(board().listed(&chat, &events))
    });
    read.await.map_err(|_| CepError::internal("work.list"))?
}
pub(super) fn register(reg: &mut Registry<CallCtx>, hub: Hub, jobs: Shared) {
    let task = json!({"session_id":"chat","task_id":"t_example"});
    let gone = "No such job of this chat, or it was kept for its hour";
    let desk = move |ctx: CallCtx| Desk { hub: hub.clone(), jobs: jobs.clone(), ctx };
    let d = desk.clone();
    reg.add(
        "work.start",
        Meta::new(Scope::Exec, "Give work to an agent of the chat, which does it in the background with the tools of the chat")
            .error(-32005, "job_limit", "The user has `voice.max_jobs_per_user` running jobs")
            .error(-32005, "agent_busy", "The agent works on another job")
            .error(-32005, "needs_2_slots", "`serving.slots` is 1: a job with an installed model would hold the only slot")
            .error(-32005, "slots_busy", "Jobs with an installed model use every slot but the one kept for calls (`data.running`, `data.slots`)")
            .error(-32005, "other_model", "An open call or a running job uses another installed model")
            .error(-32005, "model_required", "No model was named and none is chosen")
            .error(-32005, "work_limit", "Every remembered request of the user belongs to a running job")
            .error(-32005, "request_conflict", "This `request_id` was used with other parameters")
            .error(-32004, "agent_not_found", "No such agent in the session")
            .error(-32004, "model_not_found", "The model is not installed")
            .no_mcp()
            .example(
                json!({"session_id":"chat","title":"Prices","agent_name":"Researcher","message":"Compare the prices of three suppliers","request_id":"first"}),
                json!({"task_id":"t_example","status":"working","stop_confirmed":false,"title":"Prices","agent":"job-1a2b3c4d","agent_name":"Researcher","session_id":"chat/agents/job-1a2b3c4d"}),
            ),
        move |ctx, call: Call, p: Start| {
            let desk = d(ctx);
            async move {
                let owner = allowed(&call, &p.session_id, &p.project_id).await?;
                let ask = Ask {
                    owner,
                    request_id: p.request_id,
                    digest: call.digest,
                    message: p.message,
                    title: p.title,
                    agent: p.agent,
                    agent_name: p.agent_name,
                    model: p.model,
                    approval_mode: p.approval_mode,
                    spoken: None,
                };
                begin(&desk, &call, ask).await
            }
        },
    );
    reg.add(
        "work.list",
        Meta::new(Scope::Read, "The background jobs of a chat, newest first: running ones with their step, ended ones with their result")
            .no_mcp()
            .example(
                json!({"session_id":"chat"}),
                json!({"jobs":[{"task_id":"t_example","title":"Prices","agent":"job-1a2b3c4d","agent_name":"Researcher","session_id":"chat/agents/job-1a2b3c4d","model":"assistant","with":"web-search","status":"working","queued":false,"text":"price of rice","step":2,"created_at":"2026-12-23T10:00:00.000Z","ended_at":null,"reason":null,"result":null,"approval":null}]}),
            ),
        |_, call: Call, p: List| async move {
            let o = allowed(&call, &p.session_id, &p.project_id).await?;
            Ok(json!({ "jobs": list(&o.chat).await? }))
        },
    );
    reg.add(
        "work.status",
        Meta::new(Scope::Read, "Read a background job: its status, its answer, or the reason it failed")
            .error(-32004, "task_not_found", gone)
            .no_mcp()
            .example(task.clone(), json!({"task_id":"t_example","status":"completed","stop_confirmed":true,"result":{"answer":"Three points were open."}})),
        |_, call: Call, p: Task| async move {
            let o = allowed(&call, &p.session_id, &p.project_id).await?;
            answer(&call.shared.tasks, &o, &p.task_id).await
        },
    );
    reg.add(
        "work.cancel",
        Meta::new(
            Scope::Exec,
            "Stop a background job; `stop_confirmed` tells when its model has stopped",
        )
        .error(-32004, "task_not_found", gone)
        .error(-32602, "invalid_params", "The job had already ended")
        .no_mcp()
        .idempotent(true)
        .example(
            task,
            json!({"task_id":"t_example","status":"cancelled","stop_confirmed":false}),
        ),
        move |ctx, call: Call, p: Task| {
            let desk = desk(ctx);
            async move {
                let o = allowed(&call, &p.session_id, &p.project_id).await?;
                stop(&desk, &call, &o, &p.task_id).await
            }
        },
    );
}
