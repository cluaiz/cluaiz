//! Automation while the server runs: automation files, runs as CEP tasks, `concurrency`, and runs that
//! go on after a restart.

use crate::catalog::Snapshot;
use crate::engine::EngineDoor;
use crate::folders::{self, Places};
use cluaiz_agents::memory::unreadable;
use cluaiz_api::AppState;
use cluaiz_automation::journal::{self, Paths, RunStatus};
use cluaiz_automation::permissions;
use cluaiz_automation::run::{Created, RunRequest, Runner};
use cluaiz_automation::store::Store;
use cluaiz_cep::{CepError, Progress};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::Semaphore;

/// The kind of a saved automation's settings in `unreadable`
const SETTINGS: &str = "automation_settings";

/// A run's task is kept this long after it starts (the run record stays on disk regardless)
const RUN_TASK_TTL_MS: u64 = 24 * 60 * 60 * 1000;
/// Runs of one automation waiting for `concurrency: queue`, at most (*proposed*)
const MAX_QUEUED: usize = 100;
/// Runs are kept per automation at most this many, and this many days (*proposed*)
const KEEP_RUNS: usize = 200;
const KEEP_DAYS: i64 = 30;

struct AutomationRuns {
    gate: Arc<Semaphore>,
    running: Vec<(String, Arc<AtomicBool>)>,
    queued: usize,
}

pub struct Service {
    pub paths: Paths,
    pub state: Arc<AppState>,
    automations: Mutex<HashMap<String, AutomationRuns>>,
    /// What listens for the triggers of enabled automations
    pub triggers: crate::triggers::Triggers,
}

static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();

/// The one Automation service of this server
pub fn get(state: &Arc<AppState>) -> Arc<Service> {
    SERVICE
        .get_or_init(|| Arc::new(Service { paths: Paths(Arc::new(crate::runs::SessionRuns)), state: state.clone(), automations: Mutex::new(HashMap::new()), triggers: Default::default() }))
        .clone()
}

/// A run to create and start
pub struct Launch {
    /// The automation, already validated
    pub automation: Value,
    /// The project folder the automation is in
    pub project: String,
    /// What the user confirmed
    pub permissions: Value,
    pub inputs: Value,
    pub trigger: Value,
    pub dry_run: bool,
    pub mocks: Map<String, Value>,
    /// `concurrency`: queue, skip, replace or parallel
    pub mode: String,
    /// Who owns the run's task (sees it with `tasks.get`)
    pub principal: String,
    /// `{ automation, project, run_id, depth }` of the run whose `run` step started this one
    pub parent: Value,
    /// The folder of the automation file (`code` modules are found there)
    pub folder: Option<std::path::PathBuf>,
    /// Whom the run belongs to; None: who saved the automation (`runs::saver`)
    pub owner: Option<String>,
    /// The user who starts it; None: a trigger does
    pub made_by: Option<String>,
}

/// The caller id that holds the task of a run nobody waits for: the machine's own user reads its own with
/// `tasks.get`; a run of another person is read with `automations.run_get`, by who may open its project
pub fn holder(user: Option<&str>) -> String {
    match user {
        Some(user) if user != cluaiz_cep::LOCAL_USER => format!("user:{user}"),
        _ => "owner".into(),
    }
}

pub struct Launched {
    pub task: Value,
    pub run_id: String,
    /// `running`, or `queued` behind another run of the automation
    pub status: &'static str,
}

/// What a saved automation asks for that the user has not confirmed
pub struct Unconfirmed {
    pub wanted: Value,
    /// Set when only the places of its folders are open: the reason in plain words
    pub folders: Option<String>,
}

impl Unconfirmed {
    pub fn message(&self, permissions: &str) -> String {
        self.folders.clone().unwrap_or_else(|| permissions.to_owned())
    }
}

/// The permissions a saved automation asks for, when the user has not confirmed them all, or when a
/// folder leads to another place than the confirmed one. Without `project` the disk is not looked at.
pub fn unconfirmed(automation: &Value, needed: &Value, confirmed: &Value, project: Option<&Path>) -> Option<Unconfirmed> {
    let wanted = permissions::merge(automation.get("permissions").unwrap_or(&Value::Null), needed);
    if !permissions::covers(confirmed, &wanted) {
        return Some(Unconfirmed { wanted, folders: None });
    }
    let folders = match project {
        Some(project) => Places::of(&wanted, confirmed, project).ask_again(confirmed),
        None => (!folders::all_kept(confirmed, &wanted)).then(String::new),
    };
    folders.map(|why| Unconfirmed { wanted, folders: Some(why) })
}

/// `concurrency` of an automation: the short form or the object's `mode`
pub fn concurrency(automation: &Value) -> String {
    match automation.get("concurrency") {
        Some(Value::String(mode)) => mode.clone(),
        Some(Value::Object(rule)) => rule.get("mode").and_then(Value::as_str).unwrap_or("queue").to_string(),
        _ => "queue".into(),
    }
}

pub(crate) fn project_scope(project: &str) -> String {
     cluaiz_agents::workspace::project_operation(project).ok().and_then(|operation| operation.id.clone()).unwrap_or_else(|| project.to_string())
}

fn run_group(project: &str, name: &str) -> String { format!("{}/{name}", project_scope(project)) }

impl Service {
    fn automations(&self) -> std::sync::MutexGuard<'_, HashMap<String, AutomationRuns>> {
        self.automations.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The automations of the current project (the default workspace when none is chosen)
    pub async fn store(&self) -> std::io::Result<Store> {
        let workspace = self.state.current_workspace_dir.read().await.clone();
        self.store_at(&workspace.display().to_string())
    }

    /// The automations of one project folder
    pub fn store_at(&self, project: &str) -> std::io::Result<Store> {
        Store::new(self.paths.clone(), std::path::Path::new(project))
    }

    /// Whom the runs of a saved automation belong to: who saved it last, else the project's owner
    pub fn saver(&self, project: &str, name: &str) -> std::io::Result<String> {
        let store = self.store_at(project)?;
        match store.settings(name)?["made_by"].as_str() {
            Some(user) => Ok(user.to_string()),
            None => Ok(crate::runs::project_owner(&store.scope_text())),
        }
    }

    /// What is saved about an automation: whether it is on, what it may use, who saved it. None: it is there and
    /// cannot be read (`unreadable` names it); the automation then does not start by itself, and the others go on
    pub fn settings_of(store: &Store, name: &str) -> std::io::Result<Option<Value>> {
        let id = format!("{}/{name}", store.scope_text());
        match store.settings(name) {
            Ok(settings) => {
                unreadable::forget(SETTINGS, &id);
                Ok(Some(settings))
            }
            Err(error) if error.get_ref().is_some_and(|inner| inner.is::<serde_json::Error>()) => {
                unreadable::name(SETTINGS, &id);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn snapshot(&self) -> Snapshot {
        Snapshot::read(&self.state).await
    }

    pub fn runner(&self, catalog: Snapshot) -> Runner {
        Runner::new(Arc::new(EngineDoor { state: self.state.clone(), catalog }), self.paths.clone())
    }

    /// Runs going for an automation, by run id
    pub fn running(&self, project: &str, name: &str) -> Vec<String> {
        self.automations().get(&run_group(project, name)).map(|f| f.running.iter().map(|(id, _)| id.clone()).collect()).unwrap_or_default()
    }

    pub fn cancel_automation(&self, project: &str, name: &str) -> usize {
        let automations = self.automations();
        let Some(runs) = automations.get(&run_group(project, name)) else { return 0 };
        runs.running.iter().for_each(|(_, cancel)| cancel.store(true, Ordering::Relaxed));
        runs.running.len()
    }

    /// Starts a created run as a CEP task of `principal`, following `concurrency`. Answers at once
    /// with the task's view.
    pub fn start(self: &Arc<Self>, runner: Runner, mut created: Created, principal: &str, mode: &str) -> Result<Value, CepError> {
        let record = created.record().clone();
        let key = format!("{}/{}", record.key().project, record.automation);
        let gate = {
            let mut automations = self.automations();
            let runs = automations.entry(key.clone()).or_insert_with(|| AutomationRuns { gate: Arc::new(Semaphore::new(1)), running: Vec::new(), queued: 0 });
            let busy = !runs.running.is_empty() || runs.queued > 0;
            match mode {
                "skip" if busy => return Err(CepError::conflict("skipped", format!("a run of {} is going (concurrency: skip)", record.automation))),
                "queue" if runs.queued >= MAX_QUEUED => return Err(CepError::conflict("skipped", format!("{MAX_QUEUED} runs of {} are already queued", record.automation))),
                "replace" => runs.running.iter().for_each(|(_, cancel)| cancel.store(true, Ordering::Relaxed)),
                _ => {}
            }
            runs.queued += 1;
            runs.gate.clone()
        };
        let service = self.clone();
        let mode = mode.to_string();
        let (send, receive) = tokio::sync::oneshot::channel::<Created>();
        let view = self.state.cep.shared().tasks.start(principal, "automations.run", Some(RUN_TASK_TTL_MS), move |handle| async move {
            let created = receive.await.map_err(|_| CepError::internal("automations.run"))?;
            let _permit = if mode == "parallel" { None } else { gate.acquire_owned().await.ok() };
            let cancel = handle.cancel_flag();
            let run_id = created.run_id().to_string();
            {
                let mut automations = service.automations();
                if let Some(runs) = automations.get_mut(&key) {
                    runs.queued = runs.queued.saturating_sub(1);
                    runs.running.push((run_id.clone(), cancel.clone()));
                }
            }
            let reporter = handle.clone();
            let steps_done = Arc::new(std::sync::atomic::AtomicU64::new(0));
            let events = Arc::new(move |event: Value| {
                if event["event"] == "step.finished" {
                    let done = steps_done.fetch_add(1, Ordering::Relaxed) + 1;
                    reporter.progress(Progress { done, total: None, unit: Some("steps".into()), message: event["data"]["id"].as_str().map(String::from) });
                }
                reporter.event(event);
            });
            let record = runner.execute(created, cancel, events).await;
            {
                let mut automations = service.automations();
                if let Some(runs) = automations.get_mut(&key) {
                    runs.running.retain(|(id, _)| id != &run_id);
                }
            }
            if let Err(error) = journal::prune(&service.paths, &record.automation, KEEP_RUNS, KEEP_DAYS) { tracing::error!("Automation run retention failed: {error}"); }
            match record.status {
                RunStatus::Succeeded => cluaiz_cep::events::publish("automation.finished", json!({ "automation": record.automation, "project": record.project, "run_id": record.run_id, "outputs": record.outputs })),
                RunStatus::Failed => cluaiz_cep::events::publish("automation.failed", json!({ "automation": record.automation, "project": record.project, "run_id": record.run_id, "error": record.error })),
                _ => {}
            }
            serde_json::to_value(&record).map_err(|_| CepError::internal("automations.run"))
        });
        let view = match view {
            Ok(view) => view,
            Err(error) => {
                if let Some(runs) = self.automations().get_mut(&format!("{}/{}", record.project, record.automation)) {
                    runs.queued = runs.queued.saturating_sub(1);
                }
                return Err(error);
            }
        };
        if let Some(task_id) = view.get("task_id").and_then(Value::as_str) {
            created.set_task_id(task_id);
        }
        let _ = send.send(created);
        Ok(view)
    }

    /// Creates a run and starts it: `automations.run` and every trigger come here
    pub fn launch(self: &Arc<Self>, runner: Runner, launch: Launch) -> Result<Launched, CepError> {
        let Launch { automation, project, permissions, inputs, trigger, dry_run, mocks, mode, principal, parent, folder, owner, made_by } = launch;
        let owner = match owner {
            Some(owner) => owner,
            None => self.saver(&project, automation["name"].as_str().unwrap_or_default()).map_err(|error| CepError::unavailable("automation_storage", error.to_string()))?,
        };
        // Who saved it may have left the organisation of the project since: then nothing runs in it any more
        let scope = project_scope(&project);
        let role = cluaiz_agents::workspace::project_role(&owner, &scope).map_err(|error| CepError::unavailable("automation_storage", error.to_string()))?;
        if role.is_none_or(|role| role == "viewer") {
            return Err(CepError::conflict("saver_has_no_access", "the person who saved this automation may not change its project any more; save it again"));
        }
        let request = RunRequest {
            automation,
            project: project.clone(),
            permissions,
            inputs,
            trigger,
            dry_run,
            mocks,
            run_id: journal::new_run_id(),
            task_id: None,
            parent,
            rerun_of: Value::Null,
            folder,
            owner: Some(owner),
            made_by,
        };
        let created = runner.create(request).map_err(|e| CepError::unavailable("automation_storage", e.message))?;
        let run_id = created.run_id().to_string();
        let queued = mode != "parallel" && !self.running(&project, &created.record().automation).is_empty();
        let task = self.start(runner, created, &principal, &mode)?;
        Ok(Launched { task, run_id, status: if queued { "queued" } else { "running" } })
    }

    /// At start: runs that were queued, running or waiting when Automation stopped go on
    pub fn resume_all(self: &Arc<Self>) {
        let service = self.clone();
        tokio::spawn(async move {
            let runs = match journal::list_runs(&service.paths, None) { Ok(runs) => runs, Err(error) => { tracing::error!("Automation resume list unavailable: {error}"); return; } };
            let unfinished: Vec<_> = runs.into_iter().filter(|r| !r.status.is_finished()).collect();
            if unfinished.is_empty() {
                return;
            }
            for run in unfinished {
                let permissions = match service.store_at(&run.project).and_then(|store| store.settings(&run.automation)) { Ok(settings) => settings["permissions"].clone(), Err(error) => { tracing::error!("Automation resume settings unavailable: {error}"); continue; } };
                let automation = match journal::run_start(&service.paths, &run) { Ok(Some((automation, _))) => automation, Ok(None) => continue, Err(error) => { tracing::error!("Automation resume events unavailable: {error}"); continue; } };
                let catalog = service.snapshot().await;
                let runner = service.runner(catalog);
                let created = match runner.reopen(run.clone(), permissions) { Ok(Some(created)) => created, Ok(None) => continue, Err(error) => { tracing::error!("Automation reopen failed: {error}"); continue; } };
                match service.start(runner, created, &holder(run.owner.as_deref()), &concurrency(&automation)) {
                    Ok(_) => tracing::info!("Automation: run {} of {} goes on after a restart", run.run_id, run.automation),
                    Err(error) => tracing::warn!("Automation: run {} of {} could not go on: {}", run.run_id, run.automation, error.message),
                }
            }
        });
    }
}
