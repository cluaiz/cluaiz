//! What the `automations.*` methods share: names and scopes, reading an automation from params, automation
//! summaries, typed errors, and the user's confirmation of permissions.

use crate::folders::{self, Places};
use crate::service::{Service, Unconfirmed};
use cluaiz_automation::format::{parse_text, Format};
use cluaiz_automation::journal::{self, RunRecord};
use cluaiz_automation::problem::Problem;
use cluaiz_automation::store::{AutomationFile, Store};
use cluaiz_cep::error as code;
use cluaiz_cep::{Call, CepError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::path::Path;

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FormatName {
    Json,
    Yaml,
}

impl FormatName {
    pub fn format(self) -> Format {
        match self {
            FormatName::Json => Format::Json,
            FormatName::Yaml => Format::Yaml,
        }
    }
}

pub fn typed(code: i32, kind: &str, message: impl Into<String>, data: Value) -> CepError {
    let mut data = if data.is_object() { data } else { json!({}) };
    data["type"] = json!(kind);
    CepError::new(code, message, Some(data))
}

pub fn not_found(name: &str) -> CepError {
    typed(code::NOT_FOUND, "automation_not_found", format!("there is no automation named {name}"), json!({}))
}

pub fn invalid_automation(problems: &[Problem]) -> CepError {
    let errors = problems.iter().filter(|p| p.is_error()).count();
    typed(code::INVALID_PARAMS, "invalid_automation", format!("the automation has {errors} error(s); see data.problems"), json!({ "problems": problems }))
}

/// The automations of `project`, a project id from `projects.list`; without it, the current folder
/// (the default workspace when none is chosen), which is the machine's own user's unless it is a project.
/// What `user` may not open is not there for them, and a viewer of its organisation changes and starts
/// nothing in it (`write`).
pub async fn store(service: &Service, user: &str, project: Option<&str>, write: bool) -> Result<Store, CepError> {
    let Some(project) = project else {
        let store = service.store().await.map_err(|error| io("cannot open automation project", error))?;
        return match folder_role(user, &store.project_text())?.as_deref() {
            None => Err(typed(code::NOT_FOUND, "project_not_found", "there is no current project for this user; send `project`", json!({}))),
            Some("viewer") if write => Err(CepError::forbidden("write")),
            _ => Ok(store),
        };
    };
    let unavailable = |error: anyhow::Error| CepError::unavailable("automation_storage", error.to_string());
    let found = if std::path::Path::new(project).is_absolute() { None } else { cluaiz_agents::workspace::projects::Projects::shared().get(project).map_err(unavailable)? };
    let role = found.map(|found| found.project.role(user)).transpose().map_err(unavailable)?.flatten();
    match role.as_deref() {
        None => return Err(typed(code::NOT_FOUND, "project_not_found", format!("there is no project with id {project}"), json!({ "project": project }))),
        Some("viewer") if write => return Err(CepError::forbidden("write")),
        _ => {}
    }
    service.store_at(project).map_err(|error| io("cannot open automation project", error))
}

/// The role of `user` towards the project or folder `scope`; a folder that is no project is the machine's own user's
pub(crate) fn folder_role(user: &str, scope: &str) -> Result<Option<String>, CepError> {
    let id = crate::records::record_project_id(scope).map_err(|error| io("cannot read the project of a folder", error))?;
    cluaiz_agents::workspace::project_role(user, &id).map_err(|error| CepError::unavailable("automation_storage", error.to_string()))
}

/// The runs `user` may know of: those of projects it may open. A folder that is no project is the
/// machine's own user's.
pub fn seen_by(user: &str, runs: Vec<RunRecord>) -> Result<Vec<RunRecord>, CepError> {
    let mut opens = std::collections::HashMap::new();
    let mut seen = Vec::new();
    for run in runs {
        let scope = run.project_id.clone().unwrap_or_else(|| run.project.clone());
        let open = match opens.get(&scope) {
            Some(open) => *open,
            None => {
                let role = folder_role(user, &scope)?;
                *opens.entry(scope).or_insert(role.is_some())
            }
        };
        if open { seen.push(run); }
    }
    Ok(seen)
}

/// The run `run_id`, when `user` may know of it
pub fn run_of(service: &Service, user: &str, run_id: &str) -> Result<RunRecord, CepError> {
    let found = journal::find_run(&service.paths, run_id).map_err(|error| io("cannot read automation runs", error))?;
    seen_by(user, found.into_iter().collect())?.pop()
        .ok_or_else(|| typed(code::NOT_FOUND, "run_not_found", format!("there is no run {run_id} (it may have been removed by retention)"), json!({})))
}

pub fn io(what: &str, error: std::io::Error) -> CepError {
    CepError::unavailable("automation_storage", format!("{what}: {error}"))
}

/// An automation given as `automation` (JSON) or as `text` with `format`; `Err` is a parse problem
pub enum Given {
    Parsed { automation: Value, text: String, format: Format },
    Broken(Problem),
}

pub fn given(automation: Option<Value>, text: Option<String>, format: Option<FormatName>) -> Result<Given, CepError> {
    match (automation, text) {
        (Some(automation), None) => {
            let text = serde_json::to_string_pretty(&automation).unwrap_or_default() + "\n";
            if text.len() > cluaiz_automation::format::parse::MAX_TEXT_BYTES {
                return Err(typed(code::TOO_LARGE, "too_large", "the automation is over 1 MB", json!({})));
            }
            Ok(Given::Parsed { automation, text, format: Format::Json })
        }
        (None, Some(text)) => {
            let format = format.ok_or_else(|| CepError::invalid_params("`format` (json or yaml) is required with `text`", vec![json!({ "path": "format", "message": "required with text" })], None))?.format();
            match parse_text(&text, format) {
                Ok(automation) => Ok(Given::Parsed { automation, text, format }),
                Err(problem) if problem.code == "too_large" => Err(typed(code::TOO_LARGE, "too_large", problem.message, json!({}))),
                Err(problem) => Ok(Given::Broken(problem)),
            }
        }
        _ => Err(CepError::invalid_params("send `automation` (JSON) or `text` with `format`, not both", vec![], None)),
    }
}

pub fn find(store: &Store, name: &str) -> Result<AutomationFile, CepError> {
    store.find(name).map_err(|error| io("cannot read automations", error))?.ok_or_else(|| not_found(name))
}

/// The caller holds `store::lock` for the whole API mutation.
pub fn find_inner(store: &Store, name: &str) -> Result<AutomationFile, CepError> {
    store.find_inner(name).map_err(|error| io("cannot read automations", error))?.ok_or_else(|| not_found(name))
}

/// A path for people: the home folder as `~`
pub fn display(path: &std::path::Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    match dirs::home_dir().map(|h| h.display().to_string().replace('\\', "/")) {
        Some(home) if text.starts_with(&home) => format!("~{}", &text[home.len()..]),
        _ => text,
    }
}

pub fn time_text(time: std::time::SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The user confirms: the user directly, any other caller through an approval the user gives
pub fn owner_confirms(call: &Call, what: &str) -> Result<(), CepError> {
    if call.principal.owner {
        Ok(())
    } else {
        call.require_approval(what)
    }
}

/// Nothing was done: the user must agree to `open` first. Its data has what to show them
pub fn ask_user(call: &Call, open: Unconfirmed, permissions: &str, missing: Value, before: &Value, project: &Path) -> CepError {
    let mut message = open.message(permissions);
    let mut data = json!({ "permissions_needed": open.wanted, "permissions_missing": missing });
    let leads = Places::of(&open.wanted, before, project).leads();
    // Another caller does not learn what a link on this machine points to; its approval names it
    if call.principal.owner && !leads.is_empty() {
        message = format!("{message}. {}", folders::leads_text(&leads));
        data["folders_lead_to"] = json!(leads);
    }
    typed(code::CONFLICT, "permissions_unconfirmed", message, data)
}

/// The user's yes to `wanted`: the permissions to keep, with the places its folders lead to. Folders that are
/// links are confirmed only with their places in view: a caller who is the user sends them back (`shown`), for
/// another caller the approval names them
pub fn confirm(call: &Call, what: &str, wanted: &Value, before: &Value, project: &Path, shown: Option<&Map<String, Value>>) -> Result<Value, CepError> {
    let places = Places::of(wanted, before, project);
    let leads = places.leads();
    let links = folders::leads_text(&leads);
    if call.principal.owner && places.linked() && shown != Some(&leads) {
        let message = format!("{links}. Allow it only if that is the place you mean");
        return Err(typed(code::CONFLICT, "permissions_unconfirmed", message, json!({ "permissions_needed": wanted, "folders_lead_to": leads })));
    }
    let target = format!("let {what} use {wanted}{}", if links.is_empty() { links.clone() } else { format!("; {links}") });
    let approvals = &call.shared.approvals;
    let stale = |id: &String| places.linked() && !approvals.target(id).is_some_and(|text| text.contains(&links));
    if !call.principal.owner && call.approval.as_ref().is_some_and(stale) {
        // The approval was given before the link led here
        let again = approvals.request(&call.principal.id, call.method, call.digest, &target);
        return Err(CepError::approval_required(&again.id, call.method, &target, &again.expires_at));
    }
    owner_confirms(call, &target)?;
    Ok(places.confirmed(wanted.clone(), before))
}

/// The summary of `automations.get`, `automations.list` and `automations.save`
pub fn summary(service: &Service, user: &str, store: &Store, file: &AutomationFile, warnings: Option<usize>) -> Result<Value, CepError> {
    let known = Service::settings_of(store, &file.name).map_err(|error| io("cannot read automation settings", error))?;
    let (unread, settings) = (known.is_none(), known.unwrap_or_default());
    let mut out = json!({
        "name": file.name,
        "project": display(&store.project),
        "path": display(&file.path),
        "format": file.format.as_str(),
        "enabled": settings["enabled"].as_bool().unwrap_or(false),
        "updated_at": file.modified.map(time_text),
    });
    // Who saved it last; left out when it is not known
    if let Some(user) = settings["made_by"].as_str() { out["made_by"] = json!(user); }
    match &file.automation {
        Ok(automation) => {
            out["description"] = automation.get("description").cloned().unwrap_or(Value::Null);
            let enabled = out["enabled"].as_bool().unwrap_or(false);
            out["triggers"] = json!(service.triggers.statuses(&service.paths, &store.scope_text(), automation, enabled).map_err(|error| io("cannot read trigger state", error))?);
            out["hash"] = json!(cluaiz_automation::validate::hash(automation));
            out["tags"] = automation.get("meta").and_then(|m| m.get("tags")).cloned().unwrap_or(json!([]));
            out["warnings"] = json!(warnings);
        }
        Err(problem) => {
            out["enabled"] = json!(false);
            out["problems"] = json!([problem]);
        }
    }
    if unread {
        let problem = Problem::error("settings_unreadable", "", "what is saved about this automation (on or off, its permissions) cannot be read, so it does not start by itself");
        out["problems"] = json!([problem]);
    }
    let last = journal::list_runs(&service.paths, Some(&file.name)).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.into_iter().find(|r| r.project == store.project_text());
    let last = seen_by(user, last.into_iter().collect())?.pop();
    out["last_run"] = last.map(|r| json!({ "run_id": r.run_id, "status": r.status, "finished_at": r.finished_at })).unwrap_or(Value::Null);
    Ok(out)
}
