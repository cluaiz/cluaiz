//! Background jobs of a chat (`work.*`): the private task of each job, repeated requests, and whether
//! there is room for one more. The caller authorizes the session and checks the agent before each use.
use super::{failure, policy::Room, refusal::conflict, requests::Requests, session::Owner};
use cluaiz_cep::{task::TaskScope, CepError, TaskHandle, TaskStore};
use serde_json::{json, Value};
use std::{collections::HashSet, future::Future, sync::Arc, time::{Duration, Instant}};
/// The method that starts jobs; the task store counts running jobs by it
pub const METHOD: &str = "work.start";
/// Kept free at the end of a task, so a job that took all its time still ends by itself
const SPARE: Duration = Duration::from_secs(60);
/// One `work.start` request. The same `id` with other parameters (`digest`) is refused.
pub struct Request<'a> {
    pub owner: &'a Owner,
    pub id: &'a str,
    pub digest: [u8; 32],
}
pub struct Jobs {
    store: Arc<TaskStore>,
    recent: Requests,
    running: Vec<Running>,
}
/// One job, until its worker has returned
struct Running {
    task: String,
    user: String,
    /// `None`: a provider's model
    model: Option<String>,
    session: String,
}
impl Jobs {
    pub fn new(store: Arc<TaskStore>, recent: Requests) -> Self {
        Self { store, recent, running: Vec::new() }
    }
    fn forget_returned(&mut self) {
        self.running.retain(|r| self.store.is_running(&r.task));
    }
    /// The other half of `Room::admit`: a call with another installed chat model than a running job would
    /// load it only when the job ends. Keep the lock on `Jobs` until the call is open.
    pub fn admit_call(&mut self, model: &str) -> Result<(), CepError> {
        self.forget_returned();
        let mut models = self.running.iter().filter_map(|r| r.model.as_deref());
        let Some(busy) = models.find(|m| *m != model) else {
            return Ok(());
        };
        let message = "A background job uses another chat model. Start with its model, or wait until it ends";
        Err(conflict("other_model", message, json!({ "role": "chat", "model": busy })))
    }
    pub fn recent(&mut self) -> &mut Requests {
        &mut self.recent
    }
    /// The first answer to a repeated request, or `None` when it is new. Requests of jobs that ended
    /// make room for a new one, so only running jobs can fill a user's share.
    pub fn repeated(&mut self, r: &Request) -> Result<Option<Value>, CepError> {
        let (user, now) = (r.owner.principal.as_str(), Instant::now());
        let (store, id) = (&self.store, |view: &Value| view["task_id"].as_str().map(String::from));
        self.recent.make_room(user, r.id, now, |view| !id(view).is_some_and(|id| store.is_running(&id)));
        let Some(first) = self.recent.find(user, r.id, r.digest, now)? else {
            return Ok(None);
        };
        // The request ID may come from another chat of the same user: its job stays private to it
        let task = first["task_id"].as_str().unwrap_or_default();
        self.store.scoped_status(user, task, &scope(r.owner))?;
        Ok(Some(first))
    }
    /// Call `repeated` first and keep the lock on `Jobs` between the two, so two requests cannot both
    /// take the last free slot. `time` is the most the job may take; `run` ends it before that.
    pub fn start<F, Fut>(&mut self, r: &Request, mut room: Room, time: Duration, run: F) -> Result<Value, CepError>
    where
        F: FnOnce(TaskHandle) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, CepError>> + Send + 'static,
    {
        self.forget_returned();
        let user = &r.owner.principal;
        let own = self.running.iter().filter(|j| &j.user == user).count();
        let local = || self.running.iter().filter(|j| j.model.is_some());
        // A job that waits behind another one of its agent needs no slot of its own
        let others: HashSet<_> = local().map(|j| &j.session).filter(|s| **s != room.session).collect();
        let count = others.len();
        room.in_use.extend(local().filter_map(|j| j.model.clone()));
        room.admit(own, count)?;
        // `run` is called here and now: what it does before its first await is done when `start` returns
        let work = move |handle: TaskHandle| {
            let job = run(handle.clone());
            async move { job.await.inspect_err(|e| handle.reason(failure::constant(e))) }
        };
        // The store ends a task half a minute before its time is over
        let ttl = (time + SPARE).as_millis() as u64;
        let view = self.store.start_scoped(user, METHOD, Some(scope(r.owner)), Some(ttl), work)?;
        if let Some(task) = view["task_id"].as_str() {
            self.running.push(Running { task: task.to_owned(), user: user.clone(), model: room.model, session: room.session });
        }
        self.recent.keep(user, r.id, r.digest, Instant::now(), view.clone());
        Ok(view)
    }
}
/// A cancelled job answers the same again. It needs no `Jobs`, so it never waits for a job to start.
pub fn cancel(store: &TaskStore, owner: &Owner, task: &str) -> Result<Value, CepError> {
    store.scoped_cancel(&owner.principal, task, &scope(owner))
}
/// The status of a job, with its answer once it is complete
pub async fn answer(store: &TaskStore, owner: &Owner, task: &str) -> Result<Value, CepError> {
    let scope = scope(owner);
    let mut view = store.scoped_status(&owner.principal, task, &scope)?;
    if view["status"] == "completed" {
        view["result"] = store.scoped_result(&owner.principal, task, Some(&scope), 0).await?;
    }
    Ok(view)
}
fn scope(o: &Owner) -> TaskScope {
    TaskScope {
        organization: o.organization.clone(),
        project: o.project.clone(),
        chat: o.chat.clone(),
    }
}
