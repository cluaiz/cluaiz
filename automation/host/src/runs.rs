//! Runs as sessions of the Engine's memory. Each automation has a session
//! `auto_<project key>_<name>` (kind `automation`) whose folder keeps what the automation remembers
//! between runs (`state/`: settings, `changed`/`previous`, idempotency keys, trigger state).
//! An automation made in an organisation has `oauto_` in place of `auto_`. Each run is a session inside
//! it, `<automation's session>/runs/<run_id>` (kind `run`): its header holds the run record (`run`), its
//! events the run's events, its folder the files it wrote.

use cluaiz_agents::memory::{backends::config, directory, store_for, unreadable, HeaderChange, NewEvent, SessionHeader, SessionFilter};
use cluaiz_automation::journal::{project_key, RunKey, RunRecord, RunStore};
use serde_json::{Map, Value};
use std::path::PathBuf;

pub struct SessionRuns;

/// The session of an automation: the one it has, also after its project went to another organisation; for a new one
/// the letters say where it is made
pub fn automation_session(project: &str, automation: &str) -> String {
    let [personal, org] = ["auto", "oauto"].map(|word| format!("{word}_{}_{automation}", project_key(project)));
    let env = cluaiz_core::EnvironmentManager::current();
    let known = |id: &String| env.session_dir(id).is_dir() || config::route_of(id).is_some();
    if known(&personal) { return personal; }
    if known(&org) { return org; }
    let of_org = cluaiz_agents::workspace::homes::base_of(std::path::Path::new(project)).is_some()
        || cluaiz_agents::workspace::project_org(project).is_ok_and(|org| !directory::is_personal_org(&org));
    if of_org { org } else { personal }
}

/// The owner of a project; a folder that is no project is the machine's own user's
pub fn project_owner(project: &str) -> String {
    let found = cluaiz_agents::workspace::projects::Projects::shared().get(project).unwrap_or_else(|error| { tracing::warn!("The owner of project {project} cannot be read: {error:#}"); None });
    found.map_or_else(|| directory::LOCAL_USER.to_string(), |found| found.project.owner().to_string())
}

/// After a save: what the automation keeps between runs belongs to who saved it
pub fn belongs(project: &str, automation: &str, user: &str) -> std::io::Result<()> {
    let id = automation_session(project, automation);
    let store = store_for(&id);
    if store.header(&id).map_err(other)?.is_some_and(|header| directory::owner_of(&header) != user) {
        store.set_header(&id, HeaderChange { owner: Some(Some(user.into())), ..Default::default() }).map_err(other)?;
    }
    Ok(())
}

/// The session of one run
pub fn run_session(key: &RunKey) -> String {
    format!("{}/runs/{}", automation_session(&key.project, &key.automation), key.run_id)
}

fn sessions_root() -> PathBuf {
    cluaiz_agents::memory::memory_root().join("sessions")
}

/// A finished run is one `automation_run` line of the Engine's activity log (`activity.*`), with
/// the run's session (its owner and organisation), its project, status and running time
fn record_run(key: &RunKey, session: &str, status: Option<Value>) {
    let header = store_for(session).header(session).ok().flatten();
    let project = header.as_ref().and_then(|h| h.project_id.clone());
    let run = header.and_then(|h| h.run);
    let ms = run.as_ref().and_then(|run| run.get("running_ms").and_then(Value::as_u64));
    let made_by = run.as_ref().and_then(|run| run.get("made_by").cloned());
    let mut line = serde_json::json!({ "kind": "automation_run", "session": session, "automation": key.automation, "project": project, "status": status, "ms": ms, "made_by": made_by });
    if let Some(line) = line.as_object_mut() { line.retain(|_, v| !v.is_null()); }
    cluaiz_agents::memory::activity::record(line);
}

fn other(error: anyhow::Error) -> std::io::Error {
    std::io::Error::other(format!("{error:#}"))
}

/// Points a run at its project's folders as they are now (a project may have been renamed). The
/// automation's folder is inside `agents`, the folder that holds the project's `.agents`.
fn current_folder(record: &mut RunRecord, root: &std::path::Path, agents: &std::path::Path) -> std::io::Result<()> {
    if let Some(folder) = &record.folder {
        let folder = std::path::Path::new(folder);
        if !folder.starts_with(agents) {
            let relative = folder.strip_prefix(&record.project).map_err(|_| std::io::Error::other("Automation module folder is outside its project"))?;
            record.folder = Some(agents.join(relative).to_string_lossy().into_owned());
        }
    }
    record.project = root.to_string_lossy().into_owned();
    Ok(())
}

/// Makes the automation's session when it has none yet
fn ensure_automation(project: &str, automation: &str, owner: Option<&str>) -> std::io::Result<(SessionHeader, String)> {
    let id = automation_session(project, automation);
    let project_id = if std::path::Path::new(project).is_absolute() { cluaiz_agents::workspace::project_id(std::path::Path::new(project)).map_err(std::io::Error::other)? } else { project.to_string() };
    config::set_route(&id, Some(&project_id)).map_err(other)?;
    let store = store_for(&id);
    if let Some(header) = store.header(&id).map_err(other)? {
        return Ok((header, project_id));
    }
    let change = HeaderChange {
        title: Some(Some(automation.to_string())),
        project_id: Some(Some(project_id.clone())),
        kind: Some(Some("automation".into())),
        automation: Some(Some(automation.to_string())),
        owner: Some(Some(owner.map_or_else(|| project_owner(project), str::to_string))),
        ..Default::default()
    };
    store.set_header(&id, change).map(|header| (header, project_id)).map_err(other)
}

/// The project folders automations were saved in (`project` of each automation's settings)
pub fn projects() -> std::io::Result<Vec<String>> {
    let mut out: Vec<String> = cluaiz_agents::workspace::projects::Projects::shared().list().map_err(other)?.into_iter().map(|found| found.work_dir.to_string_lossy().into_owned()).collect();
    // The automations of an organisation, its teams and its users are in no project
    for home in cluaiz_agents::workspace::homes::all().map_err(other)? {
        if let Some(found) = cluaiz_agents::workspace::projects::Projects::shared().get(&home).map_err(other)? { out.push(found.work_dir.to_string_lossy().into_owned()); }
    }
    for project in native_project_paths(false) {
        if !out.contains(&project) { out.push(project); }
    }
    Ok(out)
}

/// Project paths retained in native settings, including unregistered workspaces.
pub(crate) fn native_project_paths(require_path_scope: bool) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(sessions_root()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("oauto_").or_else(|| name.strip_prefix("auto_")) else { continue };
        let settings: Option<Value> = std::fs::read(entry.path().join("state").join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        if let Some(project) = settings.as_ref().and_then(|s| s["project"].as_str()) {
            if require_path_scope && !rest.starts_with(&format!("{}_", project_key(project))) { continue; }
            if !out.iter().any(|p| p == project) {
                out.push(project.to_string());
            }
        }
    }
    out
}

/// Removes an automation's session: what it kept between runs, and the runs still inside it
pub fn forget_automation(project: &str, automation: &str) -> std::io::Result<()> {
    let id = automation_session(project, automation);
    store_for(&id).delete_session(&id).map_err(other)?;
    match std::fs::remove_dir_all(cluaiz_core::EnvironmentManager::current().session_dir(&id)) { Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error), _ => Ok(()) }
}

// Session events own id and kind. Keep step identity separate on disk and restore
// the journal's field names before replay, including after a project rename.
const STEP_FIELDS: [(&str, &str); 2] = [("id", "step_id"), ("kind", "step_kind")];

fn step_fields(event: &str, fields: &mut Map<String, Value>, storing: bool) {
    if matches!(event, "step_started" | "step_finished") {
        for (journal, stored) in STEP_FIELDS {
            let (from, to) = if storing { (journal, stored) } else { (stored, journal) };
            if let Some(value) = fields.remove(from) {
                fields.insert(to.into(), value);
            }
        }
    }
}

impl RunStore for SessionRuns {
    fn project_folder(&self, project: &str) -> std::io::Result<cluaiz_automation::journal::ProjectFolder> {
        let operation = cluaiz_agents::workspace::project_operation(project).map_err(std::io::Error::other)?;
        let id = operation.id.clone(); let root = operation.root.clone(); let agents = operation.agents.clone();
        let guard: Box<dyn std::any::Any> = if id.is_some() { Box::new(operation) } else { drop(operation); Box::new(()) };
        Ok(cluaiz_automation::journal::ProjectFolder { id, root, agents, guard })
    }
    fn records(&self, project: &str, kind: &str) -> std::io::Result<Option<Vec<(String, String)>>> { crate::records::list(project, kind) }
    fn put_record(&self, project: &str, kind: &str, name: &str, body: &str) -> std::io::Result<()> { crate::records::put(project, kind, name, body) }
    fn delete_record(&self, project: &str, kind: &str, name: &str) -> std::io::Result<()> { crate::records::delete(project, kind, name) }

    fn root(&self) -> PathBuf {
        sessions_root()
    }

    fn dir(&self, key: &RunKey) -> PathBuf {
        cluaiz_core::EnvironmentManager::current().session_dir(&run_session(key))
    }

    fn save(&self, record: &RunRecord) -> std::io::Result<()> {
        let (parent, project_id) = ensure_automation(&record.key().project, &record.automation, record.owner.as_deref())?;
        let id = run_session(&record.key());
        config::set_route(&id, Some(&project_id)).map_err(other)?;
        let change = HeaderChange {
            project_id: Some(Some(project_id)),
            title: Some(Some(format!("{} run", record.automation))),
            kind: Some(Some("run".into())),
            parent: Some(Some(parent.id.clone())),
            automation: Some(Some(record.automation.clone())),
            run: Some(Some({ let mut current = record.clone(); if let Some(id) = &record.project_id { let folder = self.project_folder(id)?; current_folder(&mut current, &folder.root, &folder.agents)?; } serde_json::to_value(current).map_err(std::io::Error::other)? })),
            owner: Some(record.owner.clone().or(parent.owner)),
            ..Default::default()
        };
        store_for(&id).set_header(&id, change).map(|_| ()).map_err(other)
    }

    fn append(&self, key: &RunKey, event: &str, data: Value) -> std::io::Result<()> {
        let id = run_session(key);
        let mut data = match data {
            Value::Object(map) => map,
            other => Map::from_iter([("value".to_string(), other)]),
        };
        step_fields(event, &mut data, true);
        let status = data.get("status").cloned();
        let store = store_for(&id);
        store.append(&id, vec![NewEvent { kind: event.to_string(), data, ts: None, id: None }]).map_err(other)?;
        store.sync(&id).map_err(other)?;
        if event == "run_ended" {
            record_run(key, &id, status);
        }
        Ok(())
    }

    fn events(&self, key: &RunKey) -> std::io::Result<Vec<(String, Value)>> {
        let id = run_session(key);
        let log = store_for(&id).read(&id).map_err(other)?;
        Ok(log.events.into_iter().map(|mut e| {
            step_fields(&e.kind, &mut e.data, false);
            (e.kind, Value::Object(e.data))
        }).collect())
    }

    fn list(&self) -> std::io::Result<Vec<RunRecord>> {
        let settings = config::StorageConfig::load().map_err(other)?;
        let mut found = std::collections::BTreeMap::new();
        for primary in config::all_rules().into_iter().map(|rule| rule.primary).collect::<std::collections::BTreeSet<_>>() {
            for header in config::record_store(&primary).map_err(other)?.list_sessions(&SessionFilter::default()).map_err(other)? {
                if header.kind.as_deref() != Some("run") || settings.resolve(&header.id, header.project_id.as_deref()).primary != primary { continue; }
                if let Some(body) = header.run {
                    let Ok(mut record) = serde_json::from_value::<RunRecord>(body) else { unreadable::name("automation_run", &header.id); continue; };
                    let mut scoped = record.clone(); scoped.project_id = header.project_id.clone();
                    if run_session(&scoped.key()) == header.id { record.project_id = scoped.project_id; }
                    if let Some(id) = &record.project_id {
                        if let Some(found) = cluaiz_agents::workspace::projects::Projects::shared().get(id).map_err(other)? { current_folder(&mut record, &found.work_dir, &found.folder)?; }
                    }
                    if run_session(&record.key()) != header.id { unreadable::name("automation_run", &header.id); continue; }
                    config::set_route(&header.id, header.project_id.as_deref()).map_err(other)?;
                    found.insert(header.id, record);
                }
            }
        }
        Ok(found.into_values().collect())
    }

    fn remove(&self, key: &RunKey) -> std::io::Result<()> {
        let id = run_session(key);
        store_for(&id).delete_session(&id).map_err(other)?;
        match std::fs::remove_dir_all(self.dir(key)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn state_dir(&self, project: &str, automation: &str) -> PathBuf {
        cluaiz_core::EnvironmentManager::current().session_dir(&automation_session(project, automation)).join("state")
    }
}

#[cfg(test)]
#[path = "test_linked_project.rs"]
mod linked_tests;
#[cfg(test)]
#[path = "test_run_activity.rs"]
mod activity_tests;
