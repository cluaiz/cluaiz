//! Listening for the triggers of enabled automations (docs/automation/triggers.md): clocks, polls,
//! folders, webhooks and Engine events. Every event goes through [`fire`], which checks the automation,
//! its permissions and the trigger's `filter` / `dedupe`, then starts a run as `automations.run` does.

mod clock;
mod events;
mod poller;
mod watcher;

pub use events::listen;

use crate::service::{self, concurrency, Launch, Launched, Service};
use cluaiz_automation::journal::Paths;
use cluaiz_automation::run::prepare_inputs;
use cluaiz_automation::trigger::webhook::Hook;
use cluaiz_automation::trigger::{self, state, state::Count, Admit, Owner};
use cluaiz_automation::validate;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Webhook requests one automation takes per minute (*proposed*)
const HOOKS_PER_MINUTE: u32 = 60;

/// What a trigger is doing now, for `automations.get` and `automations.list`
#[derive(Debug, Clone)]
pub struct Live {
    /// `active`, `disabled`, `waiting_for_permission`, `error`, `manual`
    pub status: &'static str,
    pub next_at: Option<String>,
    pub message: Option<String>,
}

impl Live {
    fn new(status: &'static str) -> Self {
        Self { status, next_at: None, message: None }
    }
    fn error(message: impl Into<String>) -> Self {
        Self { status: "error", next_at: None, message: Some(message.into()) }
    }
}

/// The live state of one automation's triggers, shared with the tasks that listen for them
pub type LiveMap = Arc<Mutex<HashMap<String, Live>>>;

pub fn set_live(live: &LiveMap, id: &str, change: impl FnOnce(&mut Live)) {
    let mut map = live.lock().unwrap_or_else(|e| e.into_inner());
    change(map.entry(id.to_string()).or_insert_with(|| Live::new("active")));
}

struct Active {
    tasks: Vec<tokio::task::AbortHandle>,
    live: LiveMap,
    hooks: Vec<(String, Hook)>,
    /// Trigger id → Engine event name
    engine: Vec<(String, String)>,
    /// Trigger id → the name of an automation's `emit` it starts on
    emits: Vec<(String, String)>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.tasks.iter().for_each(tokio::task::AbortHandle::abort);
    }
}

#[derive(Default)]
pub struct Triggers {
    active: Mutex<HashMap<String, Active>>,
    /// Webhook requests this minute, per automation
    rate: Mutex<HashMap<String, (i64, u32)>>,
    /// Automations are loaded and listening (webhooks answer `automation_starting` before)
    pub ready: AtomicBool,
}

/// `<project>/<name>`: the project folder and the automation's name
fn key(project: &str, name: &str) -> String {
    format!("{project}/{name}")
}

fn split_key(key: &str) -> Option<(String, String)> {
    key.rsplit_once('/').map(|(s, n)| (s.to_string(), n.to_string()))
}

/// What became of one event
pub enum Fired {
    Started(Launched),
    Filtered,
    Duplicate,
    /// `concurrency: skip` and a run is going, or the queue is full
    Skipped(String),
    /// The automation is no longer enabled, or has no such trigger
    Gone,
    /// The automation cannot run now (errors, permissions, inputs)
    Failed(String),
}

impl Triggers {
    fn active(&self) -> std::sync::MutexGuard<'_, HashMap<String, Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stop(&self, project: &str, name: &str) {
        self.active().remove(&key(project, name));
    }

    /// Each trigger of an automation with its live state and what it kept (counters, last error)
    pub fn statuses(&self, paths: &Paths, project: &str, automation: &Value, enabled: bool) -> std::io::Result<Vec<Value>> {
        let name = automation.get("name").and_then(Value::as_str).unwrap_or_default();
        let live: HashMap<String, Live> = self.active().get(&key(project, name)).map(|a| a.live.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default();
        let owner = Owner { paths, project, automation };
        let kept = state::read(&owner)?;
        Ok(trigger::specs(automation)
            .iter()
            .map(|spec| {
                let now = live.get(&spec.id).cloned().unwrap_or_else(|| Live::new(if spec.kind == "manual" { "manual" } else if enabled { "error" } else { "disabled" }));
                let kept = kept.get(&spec.id);
                let mut out = json!({ "id": spec.id, "kind": spec.kind, "status": now.status });
                if let Some(next) = now.next_at {
                    out["next_at"] = json!(next);
                }
                if let Some(message) = now.message {
                    out["message"] = json!(message);
                }
                if let Some(error) = kept.and_then(|k| k.get("last_error")).filter(|e| !e.is_null()) {
                    out["last_error"] = error.clone();
                }
                if let Some(counts) = kept.and_then(|k| k.get("counts")) {
                    out["counts"] = counts.clone();
                }
                if spec.kind == "webhook" {
                    out["path"] = json!(format!("/v1/hooks/{name}/{}", spec.id));
                }
                out
            })
            .collect())
    }

    /// The webhook at `/v1/hooks/<name>[/<trigger>]`: the project's automation first. Without a trigger
    /// id, only an automation with one webhook answers.
    pub fn hook(&self, name: &str, trigger: Option<&str>) -> Option<(String, String, Hook)> {
        let active = self.active();
        active.iter().find_map(|(automation_key, automation)| {
            let (project, automation_name) = split_key(automation_key)?;
            if automation_name != name {
                return None;
            }
            let hooks = &automation.hooks;
            let (id, hook) = match trigger {
                Some(id) => hooks.iter().find(|(h, _)| h == id)?,
                None if hooks.len() == 1 => &hooks[0],
                None => return None,
            };
            Some((project, id.clone(), hook.clone()))
        })
    }

    /// Automations waiting for an Engine event: (project, automation, trigger id)
    pub fn listening_for(&self, event: &str) -> Vec<(String, String, String)> {
        let active = self.active();
        let mut out = Vec::new();
        for (automation_key, automation) in active.iter() {
            let Some((project, name)) = split_key(automation_key) else { continue };
            out.extend(automation.engine.iter().filter(|(_, e)| e == event).map(|(id, _)| (project.clone(), name.clone(), id.clone())));
        }
        out
    }

    /// Automations that start on an automation's `emit` of `name`: (project, automation, trigger id). An automation never
    /// starts on its own events, so an event cannot start the automation that sends it again and again.
    pub fn listening_for_emit(&self, name: &str, from_project: &str, from_automation: &str) -> Vec<(String, String, String)> {
        let from_project = crate::service::project_scope(from_project);
        let active = self.active();
        let mut out = Vec::new();
        for (automation_key, automation) in active.iter() {
            let Some((project, automation_name)) = split_key(automation_key) else { continue };
            if project == from_project && automation_name == from_automation {
                continue;
            }
            out.extend(automation.emits.iter().filter(|(_, e)| e == name).map(|(id, _)| (project.clone(), automation_name.clone(), id.clone())));
        }
        out
    }

    /// One more webhook request for this automation this minute; `false` past the limit
    pub fn take_hook_turn(&self, name: &str) -> bool {
        let minute = chrono::Utc::now().timestamp() / 60;
        let mut rate = self.rate.lock().unwrap_or_else(|e| e.into_inner());
        let entry = rate.entry(name.to_string()).or_insert((minute, 0));
        if entry.0 != minute {
            *entry = (minute, 0);
        }
        entry.1 += 1;
        entry.1 <= HOOKS_PER_MINUTE
    }
}

/// Starts listening for every automation's triggers (at start: `startup` triggers run once)
pub async fn sync_all(service: &Arc<Service>, startup: bool) {
    // Every project that has an automation saved, and the current one
    let mut projects = match crate::runs::projects() { Ok(projects) => projects, Err(error) => { tracing::error!("Automation projects unavailable: {error}"); return; } };
    let current = match service.store().await { Ok(store) => store.project_text(), Err(error) => { tracing::error!("Automation project unavailable: {error}"); return; } };
    if !projects.iter().any(|p| cluaiz_automation::journal::project_key(p) == cluaiz_automation::journal::project_key(&current)) {
        projects.push(current);
    }
    for project in projects {
        let files = match service.store_at(&project).and_then(|store| store.list()) { Ok(files) => files, Err(error) => { tracing::error!("Automation trigger list unavailable: {error}"); continue; } };
        for file in files {
            sync(service, &project, &file.name, startup).await;
        }
    }
    service.triggers.ready.store(true, Ordering::Relaxed);
}

/// Listens for one automation's triggers as its file and settings say now: after a save, an enable or
/// a disable. Old listeners stop first.
pub async fn sync(service: &Arc<Service>, project: &str, name: &str, startup: bool) {
    let store = match service.store_at(project) { Ok(store) => store, Err(error) => { tracing::error!("Automation project unavailable: {error}"); return; } };
    let project = store.scope_text();
    service.triggers.stop(&project, name);
    let file = match store.find(name) { Ok(Some(file)) => file, Ok(None) => return, Err(error) => { tracing::error!("Automation trigger definition unavailable: {error}"); return; } };
    let live: LiveMap = Arc::new(Mutex::new(HashMap::new()));
    let mut active = Active { tasks: Vec::new(), live: live.clone(), hooks: Vec::new(), engine: Vec::new(), emits: Vec::new() };
    let Ok(automation) = file.automation else {
        service.triggers.active().insert(key(&project, name), active);
        return;
    };
    let specs = trigger::specs(&automation);
    let settings = match store.settings(name) { Ok(settings) => settings, Err(error) => { tracing::error!("Automation trigger settings unavailable: {error}"); return; } };
    let set_all = |status: Live| {
        let mut map = live.lock().unwrap_or_else(|e| e.into_inner());
        for spec in &specs {
            let now = if spec.kind == "manual" { Live::new("manual") } else { status.clone() };
            map.insert(spec.id.clone(), now);
        }
    };
    let report = validate::validate(&automation, Some(name), &service.snapshot().await);
    if settings["enabled"].as_bool() != Some(true) {
        set_all(Live::new("disabled"));
    } else if !report.valid {
        set_all(Live::error("the automation has errors; automations.validate lists them"));
    } else if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &settings["permissions"], Some(&store.project)) {
        set_all(Live { status: "waiting_for_permission", next_at: None, message: Some(open.message("the file asks for permissions not confirmed; automations.enable with permissions_confirmed")) });
    } else {
        let switched_off: Vec<&str> = settings["disabled_triggers"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let permissions = settings["permissions"].clone();
        for spec in specs.iter() {
            let id = spec.id.clone();
            if !spec.enabled() || switched_off.contains(&id.as_str()) {
                set_live(&live, &id, |l| *l = Live::new("disabled"));
                continue;
            }
            let at = Place { service: service.clone(), project: project.clone(), name: name.to_string(), live: live.clone(), id: id.clone() };
            set_live(&live, &id, |l| *l = Live::new("active"));
            match spec.kind {
                "manual" => set_live(&live, &id, |l| *l = Live::new("manual")),
                "schedule" | "every" => active.tasks.push(tokio::spawn(clock::run(at, spec.clone(), automation.clone())).abort_handle()),
                "poll" => active.tasks.push(tokio::spawn(poller::run(at, spec.clone(), automation.clone(), permissions.clone())).abort_handle()),
                "file" => active.tasks.push(tokio::spawn(watcher::run(at, spec.clone())).abort_handle()),
                "webhook" => match Hook::of(spec) {
                    Ok(hook) => active.hooks.push((id, hook)),
                    Err(message) => set_live(&live, &id, |l| *l = Live::error(message)),
                },
                "engine" => active.engine.push((id, spec.body().as_str().unwrap_or_default().to_string())),
                "event" => active.emits.push((id, spec.body().as_str().unwrap_or_default().to_string())),
                "startup" if startup => {
                    active.tasks.push(tokio::spawn(async move { at.fire(json!({})).await }).abort_handle());
                }
                _ => {}
            }
        }
    }
    service.triggers.active().insert(key(&project, name), active);
}

/// Where a listening task reports: its automation and trigger
#[derive(Clone)]
pub struct Place {
    pub service: Arc<Service>,
    /// The project folder of the automation
    pub project: String,
    pub name: String,
    pub live: LiveMap,
    pub id: String,
}

impl Place {
    pub fn set(&self, change: impl FnOnce(&mut Live)) {
        set_live(&self.live, &self.id, change);
    }

    pub async fn fire(&self, data: Value) -> Fired {
        let fired = fire(&self.service, &self.project, &self.name, &self.id, data).await;
        if let Fired::Failed(message) = &fired {
            tracing::warn!("Automation: trigger {} of {} did not start a run: {message}", self.id, self.name);
        }
        fired
    }
}

/// One event of a trigger, which no user started
pub async fn fire(service: &Arc<Service>, project: &str, name: &str, id: &str, data: Value) -> Fired {
    fire_as(service, project, name, id, data, None).await
}

/// The automation is read again, checked, and a run starts if every check passes. `made_by`: the user
/// whose chat or program called it
pub async fn fire_as(service: &Arc<Service>, project: &str, name: &str, id: &str, data: Value, made_by: Option<String>) -> Fired {
    let store = match service.store_at(project) { Ok(store) => store, Err(error) => return Fired::Failed(error.to_string()) };
    let file = match store.find(name) { Ok(Some(file)) => file, Ok(None) => return Fired::Gone, Err(error) => return Fired::Failed(error.to_string()) };
    let Ok(automation) = file.automation else { return Fired::Gone };
    let settings = match store.settings(name) { Ok(settings) => settings, Err(error) => return Fired::Failed(error.to_string()) };
    let switched_off = settings["disabled_triggers"].as_array().is_some_and(|a| a.iter().any(|t| t == id));
    let Some(spec) = trigger::specs(&automation).into_iter().find(|s| s.id == id) else { return Fired::Gone };
    if settings["enabled"].as_bool() != Some(true) || switched_off || !spec.enabled() {
        return Fired::Gone;
    }
    let scope = store.scope_text();
    let owner = Owner { paths: &service.paths, project: &scope, automation: &automation };
    let failed = |message: String| {
        if let Err(error) = state::failed(&owner, id, &message) { return Fired::Failed(format!("{message}; Automation state: {error}")); }
        Fired::Failed(message)
    };
    let catalog = service.snapshot().await;
    let report = validate::validate(&automation, Some(name), &catalog);
    if !report.valid {
        return failed("the automation has errors; automations.validate lists them".into());
    }
    if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &settings["permissions"], Some(&store.project)) {
        return failed(open.message("the file asks for permissions the owner has not confirmed"));
    }
    let (trigger_data, inputs) = match trigger::admit(&owner, &spec, data, chrono::Utc::now()) {
        Ok(Admit::Run { trigger, inputs }) => (trigger, inputs),
        Ok(Admit::Filtered) => {
            if let Err(error) = state::count(&owner, id, Count::Filtered) { return Fired::Failed(format!("Automation state: {error}")); }
            return Fired::Filtered;
        }
        Ok(Admit::Duplicate) => {
            if let Err(error) = state::count(&owner, id, Count::Duplicate) { return Fired::Failed(format!("Automation state: {error}")); }
            return Fired::Duplicate;
        }
        Err(error) => return failed(format!("{}: {}", error.kind, error.message)),
    };
    if let Err(error) = prepare_inputs(&automation, &inputs) {
        return failed(format!("the trigger's inputs: {}", error.message));
    }
    let mode = concurrency(&automation);
    let folder = file.path.parent().map(std::path::PathBuf::from);
    let user = match service.saver(project, name) { Ok(user) => user, Err(error) => return Fired::Failed(error.to_string()) };
    let launch = Launch { automation: automation.clone(), project: project.to_string(), permissions: settings["permissions"].clone(), inputs, trigger: trigger_data, dry_run: false, mocks: Default::default(), mode, principal: service::holder(Some(&user)), parent: Value::Null, folder, owner: Some(user), made_by };
    match service.launch(service.runner(catalog), launch) {
        Ok(launched) => {
            if let Err(error) = state::count(&owner, id, Count::Runs).and_then(|()| state::worked(&owner, id)) {
                tracing::error!("Automation run {} started but trigger state failed: {error}", launched.run_id);
            }
            tracing::info!("Automation: {} started run {} of {name}", spec.id, launched.run_id);
            Fired::Started(launched)
        }
        Err(error) if error.data.as_ref().and_then(|d| d.get("type")).and_then(Value::as_str) == Some("skipped") => {
            if let Err(error) = state::count(&owner, id, Count::Skipped) { return Fired::Failed(format!("Automation state: {error}")); }
            Fired::Skipped(error.message)
        }
        Err(error) => failed(error.message),
    }
}
