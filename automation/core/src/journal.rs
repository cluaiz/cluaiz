//! Run records (docs/automation/runs.md). A run is a session of the Engine's memory,
//! `<automation session>/runs/<run_id>`, kept by the host's [`RunStore`]: the session header holds
//! the run record, the session's events one line per run event (flushed before the next step
//! starts). The first event, `run_created`, holds the automation as the run used it and the whole
//! trigger. Files the run writes are in the run's folder (`files/`).

use crate::error::AutomationError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Which run: its automation (project and name) and its id
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunKey {
    pub project: String,
    pub automation: String,
    pub run_id: String,
}

/// A current project folder; the host may retain its existing folder-operation guard.
pub struct ProjectFolder {
    pub id: Option<String>,
    /// The project's folder: the `project` of its runs
    pub root: PathBuf,
    /// The folder whose `.agents/automations` holds the automation files (a linked project's
    /// workspace folder, not the user's folder)
    pub agents: PathBuf,
    pub guard: Box<dyn std::any::Any>,
}

/// Where runs and per-automation state are kept. The Engine keeps them as sessions; tests and
/// tools without the Engine use [`FolderRuns`].
pub trait RunStore: Send + Sync {
    fn project_folder(&self, project: &str) -> std::io::Result<ProjectFolder> {
        Ok(ProjectFolder { id: None, root: PathBuf::from(project), agents: PathBuf::from(project), guard: Box::new(()) })
    }

    /// The folder every run folder is inside; file references (`$file`) are relative to it
    fn root(&self) -> PathBuf;
    /// The folder of one run (`files/`, the run's webhook token)
    fn dir(&self, key: &RunKey) -> PathBuf;
    /// Writes the run record (the run is made when new)
    fn save(&self, record: &RunRecord) -> std::io::Result<()>;
    /// One event, durable before this returns
    fn append(&self, key: &RunKey, event: &str, data: Value) -> std::io::Result<()>;
    /// The run's events, oldest first: (event, data)
    fn events(&self, key: &RunKey) -> std::io::Result<Vec<(String, Value)>>;
    /// Every run record
    fn list(&self) -> std::io::Result<Vec<RunRecord>>;
    fn remove(&self, key: &RunKey) -> std::io::Result<()>;
    /// Values kept between runs of one automation (`changed`/`previous`, idempotency keys, triggers)
    fn state_dir(&self, project: &str, automation: &str) -> PathBuf;
    /// Database-primary project files; None selects the existing native-file owner.
    fn records(&self, _project: &str, _kind: &str) -> std::io::Result<Option<Vec<(String, String)>>> { Ok(None) }
    /// Native-file owners still write their files; the host forwards primary/replica records.
    fn put_record(&self, _project: &str, _kind: &str, _name: &str, _body: &str) -> std::io::Result<()> { Ok(()) }
    fn delete_record(&self, _project: &str, _kind: &str, _name: &str) -> std::io::Result<()> { Ok(()) }
}

/// The run store Automation writes to
#[derive(Clone)]
pub struct Paths(pub Arc<dyn RunStore>);

impl std::fmt::Debug for Paths {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Paths({})", self.0.root().display())
    }
}

impl Paths {
    /// Runs in plain files under `root` ([`FolderRuns`])
    pub fn folder(root: PathBuf) -> Paths {
        Paths(Arc::new(FolderRuns { root }))
    }
    pub fn root(&self) -> PathBuf {
        self.0.root()
    }
    pub fn state_dir(&self, project: &str, automation: &str) -> PathBuf {
        self.0.state_dir(project, automation)
    }
    pub fn run_dir(&self, record: &RunRecord) -> PathBuf {
        self.0.dir(&record.key())
    }

    pub(crate) fn read_state(&self, project: &str, automation: &str, file: &str) -> std::io::Result<Option<String>> {
        let lease = self.0.project_folder(project)?;
        let project = lease.id.as_deref().unwrap_or(project);
        let key = state_key(automation, file)?;
        if let Some(records) = self.0.records(project, "automation_run")? { return Ok(records.into_iter().find(|(name, _)| name == &key).map(|(_, body)| body)); }
        match std::fs::read_to_string(self.state_dir(project, automation).join(file)) { Ok(body) => Ok(Some(body)), Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(error) => Err(error) }
    }

    pub(crate) fn write_state(&self, project: &str, automation: &str, file: &str, body: &str) -> std::io::Result<()> {
        let lease = self.0.project_folder(project)?;
        let project = lease.id.as_deref().unwrap_or(project);
        self.0.put_record(project, "automation_run", &state_key(automation, file)?, body)?;
        let dir = self.state_dir(project, automation);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(file);
        let temporary = temporary_of(&path);
        std::fs::write(&temporary, body)?;
        std::fs::rename(temporary, path)
    }
}

/// The file a new content is written to before it takes the place of `path`. It carries the process
/// id: two programs on one home (the server and a command) never rename each other's file away.
pub(crate) fn temporary_of(path: &Path) -> PathBuf {
    path.with_extension(format!("{}.tmp", std::process::id()))
}

fn state_key(automation: &str, file: &str) -> std::io::Result<String> {
    if !crate::format::check::valid_name(automation) || file.is_empty() || file.chars().any(char::is_control) || file.contains(['/', '\\', ':']) || matches!(file, "." | "..") { return Err(std::io::Error::other("Invalid automation state key")); }
    Ok(format!("{automation}/{file}"))
}

/// A short stable name for a project folder, safe in a file or session name: the first 8 hex
/// characters of the SHA-256 of the folder written with `/`, lower case, no `/` at the end (the same
/// on every machine and Rust version, so scripts can make it too)
pub fn project_key(project: &str) -> String {
    use sha2::{Digest, Sha256};
    let plain = project.replace('\\', "/").trim_end_matches('/').to_lowercase();
    Sha256::digest(plain.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// Runs in plain files under one folder: `<root>/<run_id>/run.json` and `events.jsonl`, state in
/// `<root>/state/`. For tests and tools without the Engine.
pub struct FolderRuns {
    pub root: PathBuf,
}

impl RunStore for FolderRuns {
    fn root(&self) -> PathBuf {
        self.root.clone()
    }
    fn dir(&self, key: &RunKey) -> PathBuf {
        self.root.join(&key.run_id)
    }
    fn save(&self, record: &RunRecord) -> std::io::Result<()> {
        let dir = self.dir(&record.key());
        std::fs::create_dir_all(&dir)?;
        write_json(&dir.join("run.json"), &serde_json::to_value(record).unwrap_or_default())
    }
    fn append(&self, key: &RunKey, event: &str, data: Value) -> std::io::Result<()> {
        use std::io::Write;
        let dir = self.dir(key);
        std::fs::create_dir_all(&dir)?;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("events.jsonl"))?;
        writeln!(file, "{}", json!({ "at": now_text(), "event": event, "data": data }))?;
        file.sync_data()
    }
    fn events(&self, key: &RunKey) -> std::io::Result<Vec<(String, Value)>> {
        let text = match std::fs::read_to_string(self.dir(key).join("events.jsonl")) { Ok(text) => text, Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()), Err(error) => return Err(error) };
        text.lines().map(|line| { let value: Value = serde_json::from_str(line).map_err(std::io::Error::other)?; Ok((value["event"].as_str().unwrap_or_default().to_string(), value["data"].clone())) }).collect()
    }
    fn list(&self) -> std::io::Result<Vec<RunRecord>> {
        let entries = match std::fs::read_dir(&self.root) { Ok(entries) => entries, Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()), Err(error) => return Err(error) };
        let mut records = Vec::new();
        for entry in entries {
            let file = entry?.path().join("run.json");
            match std::fs::read(file) { Ok(body) => records.push(serde_json::from_slice(&body).map_err(std::io::Error::other)?), Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}, Err(error) => return Err(error) }
        }
        Ok(records)
    }
    fn remove(&self, key: &RunKey) -> std::io::Result<()> {
        std::fs::remove_dir_all(self.dir(key))
    }
    fn state_dir(&self, project: &str, automation: &str) -> PathBuf {
        self.root.join("state").join(project_key(project)).join(automation)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    Waiting,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn is_finished(self) -> bool {
        matches!(self, RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled)
    }
}

/// The run record (the `run` field of the run's session header): the run object of
/// `automations.runs` and `automations.run_get`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub run_id: String,
    /// The automation's name
    pub automation: String,
    /// The project folder the automation is in
    pub project: String,
    #[serde(skip)]
    pub project_id: Option<String>,
    pub hash: String,
    pub status: RunStatus,
    /// `{ id, kind, at }`; the whole trigger data is in the run's first event
    pub trigger: Value,
    pub inputs: Value,
    pub outputs: Value,
    pub error: Option<AutomationError>,
    pub waiting_for: Value,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub running_ms: u64,
    pub steps_done: u64,
    pub task_id: Option<String>,
    pub parent: Value,
    pub rerun_of: Value,
    pub dry_run: bool,
    /// How many times the run was resumed after a restart
    #[serde(default)]
    pub attempt: u32,
    /// The folder of the automation's file when the run started (`code` modules are found there)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The user it belongs to and acts for: who saved the automation (who ran it, when it is not saved)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The user who started it; none when a trigger did, or when it is not known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<String>,
}

impl RunRecord {
    pub fn key(&self) -> RunKey {
        RunKey { project: self.project_id.clone().unwrap_or_else(|| self.project.clone()), automation: self.automation.clone(), run_id: self.run_id.clone() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub started_at: String,
    pub ms: u64,
    pub error: Option<AutomationError>,
}

/// One record per step that started (and per item of `each`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepRecord {
    pub id: String,
    pub place: String,
    pub kind: String,
    pub status: String,
    pub item: Value,
    pub attempts: Vec<Attempt>,
    pub input: Value,
    pub output: Value,
    pub error: Option<AutomationError>,
    pub tokens: Value,
    pub model: Option<String>,
    pub detail: Value,
}

/// The key a step record is found by again after a restart: its place and its item
pub fn record_key(place: &str, item: &Value) -> String {
    if item.is_null() {
        place.to_string()
    } else {
        format!("{place}#{item}")
    }
}

pub fn now_text() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// An open run: its events and record go to the run store, its files to its folder
pub struct RunDir {
    pub dir: PathBuf,
    key: RunKey,
    store: Paths,
    /// Secret values: written as `***` wherever they appear
    secrets: Vec<String>,
}

/// Secrets shorter than this are not masked: they would hide ordinary words
const SHORTEST_SECRET: usize = 4;

/// The values of an automation's `secrets` (environment variables) where the run is
pub fn secret_values(automation: &Value) -> Vec<String> {
    automation.get("secrets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter_map(|name| std::env::var(name).ok()).filter(|v| v.len() >= SHORTEST_SECRET).collect()
}

/// Every secret value inside strings becomes `***`
pub fn mask(value: &mut Value, secrets: &[String]) {
    if secrets.is_empty() {
        return;
    }
    match value {
        Value::String(text) => {
            for secret in secrets {
                if text.contains(secret.as_str()) {
                    *text = text.replace(secret.as_str(), "***");
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| mask(v, secrets)),
        Value::Object(map) => map.values_mut().for_each(|v| mask(v, secrets)),
        _ => {}
    }
}

impl RunDir {
    /// A new run: its record, and its first event with the automation and the whole trigger
    pub fn create(paths: &Paths, record: &RunRecord, automation: &Value, trigger: &Value) -> std::io::Result<RunDir> {
        let mut run = Self::open(paths, record);
        run.set_secrets(secret_values(automation));
        std::fs::create_dir_all(run.files())?;
        run.save(record)?;
        run.append("run_created", json!({ "run_id": record.run_id, "trigger": trigger, "automation": automation }))?;
        Ok(run)
    }

    /// An existing run, to go on writing its events
    pub fn open(paths: &Paths, record: &RunRecord) -> RunDir {
        RunDir { dir: paths.run_dir(record), key: record.key(), store: paths.clone(), secrets: Vec::new() }
    }

    /// Values never written to this run's record or events
    pub fn set_secrets(&mut self, secrets: Vec<String>) {
        self.secrets = secrets;
    }

    pub fn secrets(&self) -> &[String] {
        &self.secrets
    }

    pub fn key(&self) -> &RunKey { &self.key }

    pub fn save(&self, record: &RunRecord) -> std::io::Result<()> {
        let mut value = serde_json::to_value(record).unwrap_or_default();
        mask(&mut value, &self.secrets);
        let mut masked: RunRecord = serde_json::from_value(value).map_err(std::io::Error::other)?;
        masked.project_id = record.project_id.clone();
        let record = masked;
        self.store.0.save(&record)
    }

    /// One event, durable before the run goes on
    pub fn append(&self, event: &str, data: Value) -> std::io::Result<()> {
        let mut data = data;
        mask(&mut data, &self.secrets);
        self.store.0.append(&self.key, event, data)
    }

    pub fn files(&self) -> PathBuf {
        self.dir.join("files")
    }
}

fn write_json(path: &Path, value: &Value) -> std::io::Result<()> {
    let temporary = temporary_of(path);
    std::fs::write(&temporary, serde_json::to_vec_pretty(value).unwrap_or_default())?;
    std::fs::rename(&temporary, path)
}

/// The proof of a run's own webhook address: made once per run, kept in its folder (not in
/// `run.json`, which readers of the run see)
pub fn hook_token(dir: &Path) -> String {
    let path = dir.join("hook.token");
    if let Ok(token) = std::fs::read_to_string(&path) {
        if token.trim().len() >= 32 {
            return token.trim().to_string();
        }
    }
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let _ = std::fs::write(&path, &token);
    token
}

pub fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// What the journal says about steps: finished records, and steps that started and never finished
#[derive(Debug, Default)]
pub struct Journal {
    pub finished: Vec<StepRecord>,
    pub unfinished: Vec<Unfinished>,
    /// What waiting steps wrote when they started waiting (their deadline), by place and item
    pub waiting: std::collections::HashMap<String, Value>,
    /// Step id → how many records had finished when it first started
    pub started: std::collections::HashMap<String, usize>,
}

/// A step that started and has not finished: running now, or cut off by a restart
#[derive(Debug, Clone)]
pub struct Unfinished {
    pub id: String,
    pub place: String,
    pub kind: String,
    pub item: Value,
}

impl Journal {
    pub fn finished_by_key(&self) -> std::collections::HashMap<String, StepRecord> {
        self.finished.iter().map(|r| (record_key(&r.place, &r.item), r.clone())).collect()
    }
}

/// What the run's events say about its steps
pub fn read_journal(paths: &Paths, record: &RunRecord) -> std::io::Result<Journal> {
    Ok(journal_of(&paths.0.events(&record.key())?))
}

/// The same, from events already read
pub fn journal_of(events: &[(String, Value)]) -> Journal {
    let mut journal = Journal::default();
    let mut started: Vec<Unfinished> = Vec::new();
    for (event, data) in events {
        match event.as_str() {
            "step_started" => {
                if let Some(id) = data["id"].as_str() {
                    journal.started.entry(id.to_string()).or_insert(journal.finished.len());
                }
                let text = |key: &str| data[key].as_str().unwrap_or_default().to_string();
                started.push(Unfinished { id: text("id"), place: text("place"), kind: text("kind"), item: data["item"].clone() });
            }
            "step_waiting" => {
                let key = record_key(data["place"].as_str().unwrap_or_default(), &data["item"]);
                journal.waiting.insert(key, data.clone());
            }
            "step_finished" => {
                if let Ok(record) = serde_json::from_value::<StepRecord>(data.clone()) {
                    started.retain(|step| !(step.place == record.place && step.item == record.item));
                    journal.finished.push(record);
                }
            }
            _ => {}
        }
    }
    journal.unfinished = started;
    journal
}

/// The automation as the run used it, and the whole trigger (from `run_created`)
pub fn run_start(paths: &Paths, record: &RunRecord) -> std::io::Result<Option<(Value, Value)>> {
    let events = paths.0.events(&record.key())?;
    Ok(events.into_iter().find(|(event, _)| event == "run_created").map(|(_, data)| (data["automation"].clone(), data["trigger"].clone())))
}

/// Runs of one automation (or all), newest first
pub fn list_runs(paths: &Paths, automation: Option<&str>) -> std::io::Result<Vec<RunRecord>> {
    let mut out: Vec<RunRecord> = paths.0.list()?.into_iter().filter(|r| automation.is_none_or(|f| r.automation == f)).collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.run_id.cmp(&a.run_id)));
    Ok(out)
}

/// Finds a run by id (ids are unique on this machine)
pub fn find_run(paths: &Paths, run_id: &str) -> std::io::Result<Option<RunRecord>> {
    if !run_id.starts_with("run_") || run_id.contains(['/', '\\', '.']) {
        return Ok(None);
    }
    Ok(paths.0.list()?.into_iter().find(|r| r.run_id == run_id))
}

/// Removes the oldest finished runs past `keep_runs`, and finished runs older than `keep_days`
pub fn prune(paths: &Paths, automation: &str, keep_runs: usize, keep_days: i64) -> std::io::Result<usize> {
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(keep_days)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut removed = 0;
    for (n, run) in list_runs(paths, Some(automation))?.into_iter().enumerate() {
        if run.status.is_finished() && (n >= keep_runs || run.created_at < cutoff) {
            paths.0.remove(&run.key())?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// A new run id: `run_` and 12 hex characters
pub fn new_run_id() -> String {
    format!("run_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_files_validate_keys_and_report_io_errors() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let paths = Paths::folder(temp.path().join("runs"));
        assert!(paths.read_state("project", "news", "state.json")?.is_none());
        paths.write_state("project", "news", "state.json", "{\"value\":1}")?;
        assert_eq!(paths.read_state("project", "news", "state.json")?.as_deref(), Some("{\"value\":1}"));
        assert_eq!(std::fs::read_to_string(paths.state_dir("project", "news").join("state.json"))?, "{\"value\":1}");
        for (automation, file) in [("../news", "state.json"), ("news", "../escape"), ("news", "bad\\file"), ("news", "bad\0file")] {
            assert!(paths.read_state("project", automation, file).is_err());
            assert!(paths.write_state("project", automation, file, "bad").is_err());
        }
        let bad = paths.state_dir("project", "news").join("directory.json");
        std::fs::create_dir_all(&bad)?;
        assert!(paths.read_state("project", "news", "directory.json").is_err());
        assert!(paths.write_state("project", "news", "directory.json", "{}").is_err());
        Ok(())
    }

    #[test]
    fn a_step_that_has_not_finished_keeps_its_id_and_kind() {
        let finished = StepRecord { id: "calc".into(), place: "steps[0]".into(), kind: "tool".into(), status: "succeeded".into(), item: Value::Null, attempts: Vec::new(), input: Value::Null, output: Value::Null, error: None, tokens: Value::Null, model: None, detail: Value::Null };
        let events = vec![
            ("step_started".to_string(), json!({ "id": "calc", "place": "steps[0]", "kind": "tool", "item": null })),
            ("step_started".to_string(), json!({ "id": "now", "place": "steps[1]", "kind": "tool", "item": null })),
            ("step_finished".to_string(), serde_json::to_value(finished).unwrap()),
        ];
        let journal = journal_of(&events);
        assert_eq!(journal.finished.len(), 1);
        let running: Vec<_> = journal.unfinished.iter().map(|step| (step.id.as_str(), step.place.as_str(), step.kind.as_str())).collect();
        assert_eq!(running, [("now", "steps[1]", "tool")]);
    }

    #[test]
    fn project_keys_are_stable() {
        assert_eq!(project_key("C:\\Work\\Reports\\"), project_key("c:/work/reports"));
        // sha256("c:/work/reports"), first 4 bytes
        assert_eq!(project_key("c:/work/reports"), "e6fd4166");
    }
}
