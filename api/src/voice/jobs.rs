//! Background jobs of a chat (`work.*`): the private task of each job, repeated requests, and whether
//! there is room for one more. The caller authorizes the session and checks the agent before each use.
use super::{failure, policy::Room, refusal::conflict, requests::Requests, session::Owner};
use cluaiz_cep::{task::TaskScope, CepError, TaskHandle, TaskStore};
use serde_json::{json, Value};
use std::{future::Future, sync::Arc, time::Instant};
/// The method that starts jobs; the task store counts running jobs by it
pub const METHOD: &str = "work.start";
/// One `work.start` request. The same `id` with other parameters (`digest`) is refused.
pub struct Request<'a> {
    pub owner: &'a Owner,
    pub id: &'a str,
    pub digest: [u8; 32],
}
pub struct Jobs {
    store: Arc<TaskStore>,
    recent: Requests,
    /// The task and the model of each job, until its worker has returned
    models: Vec<(String, String)>,
}
impl Jobs {
    pub fn new(store: Arc<TaskStore>, recent: Requests) -> Self {
        Self { store, recent, models: Vec::new() }
    }
    /// The other half of `Room::admit`: a call with another chat model than a running job would load
    /// it only when the job ends. Keep the lock on `Jobs` until the call is open.
    pub fn admit_call(&mut self, model: &str) -> Result<(), CepError> {
        self.models.retain(|(task, _)| self.store.is_running(task));
        let Some((_, busy)) = self.models.iter().find(|(_, m)| m != model) else {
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
        self.status(r.owner, first["task_id"].as_str().unwrap_or_default())?;
        Ok(Some(first))
    }
    /// Call `repeated` first and keep the lock on `Jobs` between the two, so two requests cannot both
    /// take the last free slot.
    pub fn start<F, Fut>(&mut self, r: &Request, room: &Room, run: F) -> Result<Value, CepError>
    where
        F: FnOnce(TaskHandle) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, CepError>> + Send + 'static,
    {
        room.admit(self.store.running(METHOD))?;
        let user = &r.owner.principal;
        let work = move |handle: TaskHandle| async move {
            if handle.is_cancelled() {
                return Err(CepError::cancelled());
            }
            run(handle.clone()).await.inspect_err(|e| handle.reason(failure::constant(e)))
        };
        let view = self.store.start_scoped(user, METHOD, Some(scope(r.owner)), None, work)?;
        self.models.retain(|(task, _)| self.store.is_running(task));
        if let Some(task) = view["task_id"].as_str() {
            self.models.push((task.to_owned(), room.model.clone()));
        }
        self.recent.keep(user, r.id, r.digest, Instant::now(), view.clone());
        Ok(view)
    }
    pub fn status(&self, owner: &Owner, task: &str) -> Result<Value, CepError> {
        self.store.scoped_status(&owner.principal, task, &scope(owner))
    }
    /// A cancelled job answers the same again.
    pub fn cancel(&self, owner: &Owner, task: &str) -> Result<Value, CepError> {
        self.store.scoped_cancel(&owner.principal, task, &scope(owner))
    }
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
