//! Runs as sessions of the Engine's memory. Each automation has a session
//! `auto_<project key>_<name>` (kind `automation`) whose folder keeps what the automation remembers
//! between runs (`state/`: settings, `changed`/`previous`, idempotency keys, trigger state). Each
//! run is a session inside it, `auto_<project key>_<name>/runs/<run_id>` (kind `run`): its header
//! holds the run record (`run`), its events the run's events, its folder the files it wrote.

use cluaiz_agents::memory::{directory, store_for, HeaderChange, NewEvent, SessionHeader};
use cluaiz_automation::journal::{project_key, RunKey, RunRecord, RunStore};
use serde_json::{Map, Value};
use std::path::PathBuf;

/// The local user: runs belong to the owner until logins come (version 3)
const OWNER: &str = "u_owner";

pub struct SessionRuns;

/// The session of an automation
pub fn automation_session(project: &str, automation: &str) -> String {
    format!("auto_{}_{automation}", project_key(project))
}

/// The session of one run
pub fn run_session(key: &RunKey) -> String {
    format!("{}/runs/{}", automation_session(&key.project, &key.automation), key.run_id)
}

fn sessions_root() -> PathBuf {
    cluaiz_agents::memory::memory_root().join("sessions")
}

fn other(error: anyhow::Error) -> std::io::Error {
    std::io::Error::other(format!("{error:#}"))
}

/// Makes the automation's session when it has none yet
fn ensure_automation(project: &str, automation: &str) -> std::io::Result<SessionHeader> {
    let id = automation_session(project, automation);
    let store = store_for(&id);
    if let Some(header) = store.header(&id).map_err(other)? {
        return Ok(header);
    }
    let change = HeaderChange {
        title: Some(Some(automation.to_string())),
        kind: Some(Some("automation".into())),
        automation: Some(Some(automation.to_string())),
        owner: Some(Some(OWNER.into())),
        org_id: Some(Some(directory::working_org(OWNER).map_err(other)?)),
        ..Default::default()
    };
    store.set_header(&id, change).map_err(other)
}

/// The project folders automations were saved in (`project` of each automation's settings)
pub fn projects() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(sessions_root()).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with("auto_") {
            continue;
        }
        let settings: Option<Value> = std::fs::read(entry.path().join("state").join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        if let Some(project) = settings.as_ref().and_then(|s| s["project"].as_str()) {
            if !out.iter().any(|p| p == project) {
                out.push(project.to_string());
            }
        }
    }
    out
}

/// Removes an automation's session: what it kept between runs, and the runs still inside it
pub fn forget_automation(project: &str, automation: &str) {
    let id = automation_session(project, automation);
    let _ = store_for(&id).delete_session(&id);
    let _ = std::fs::remove_dir_all(cluaiz_core::EnvironmentManager::current().session_dir(&id));
}

impl RunStore for SessionRuns {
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
        let parent = ensure_automation(&record.project, &record.automation)?;
        let id = run_session(&record.key());
        let change = HeaderChange {
            title: Some(Some(format!("{} run", record.automation))),
            kind: Some(Some("run".into())),
            parent: Some(Some(parent.id.clone())),
            automation: Some(Some(record.automation.clone())),
            run: Some(Some(serde_json::to_value(record).unwrap_or_default())),
            owner: Some(parent.owner.clone()),
            org_id: Some(Some(directory::org_of(&parent))),
            ..Default::default()
        };
        store_for(&id).set_header(&id, change).map(|_| ()).map_err(other)
    }

    fn append(&self, key: &RunKey, event: &str, data: Value) -> std::io::Result<()> {
        let id = run_session(key);
        let data = match data {
            Value::Object(map) => map,
            other => Map::from_iter([("value".to_string(), other)]),
        };
        let store = store_for(&id);
        store.append(&id, vec![NewEvent { kind: event.to_string(), data, ts: None, id: None }]).map_err(other)?;
        store.sync(&id).map_err(other)
    }

    fn events(&self, key: &RunKey) -> std::io::Result<Vec<(String, Value)>> {
        let id = run_session(key);
        let log = store_for(&id).read(&id).map_err(other)?;
        Ok(log.events.into_iter().map(|e| (e.kind, Value::Object(e.data))).collect())
    }

    fn list(&self) -> std::io::Result<Vec<RunRecord>> {
        let mut out = Vec::new();
        for automation in std::fs::read_dir(sessions_root()).into_iter().flatten().flatten() {
            let name = automation.file_name().to_string_lossy().to_string();
            if !name.starts_with("auto_") {
                continue;
            }
            for run in std::fs::read_dir(automation.path().join("runs")).into_iter().flatten().flatten() {
                let id = format!("{name}/runs/{}", run.file_name().to_string_lossy());
                let header = store_for(&id).header(&id).ok().flatten();
                if let Some(record) = header.and_then(|h| h.run).and_then(|r| serde_json::from_value::<RunRecord>(r).ok()) {
                    out.push(record);
                }
            }
        }
        Ok(out)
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
