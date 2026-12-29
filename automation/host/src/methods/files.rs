//! `automations.schema`, `automations.validate`, `automations.save`, `automations.get`, `automations.list`, `automations.delete`
//! (docs/automation/methods/).

use super::common::{self, confirm, given, owner_confirms, typed, FormatName, Given};
use crate::folders::narrowed;
use crate::service;
use cluaiz_agents::memory::backends::records;
use cluaiz_api::cep::{deletion, CallCtx};
use cluaiz_automation::format::{json_schema, tables};
use cluaiz_automation::journal;
use cluaiz_automation::permissions;
use cluaiz_automation::store;
use cluaiz_automation::validate::{self, Report};
use cluaiz_cep::error as code;
use cluaiz_cep::{Call, CepError};
use cluaiz_core::{DeleteError, DeleteMode};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchemaParams {
    /// A format version such as `cluaiz.automation/1`; default the newest
    pub version: Option<String>,
    /// The short schema for the argument of a function a model calls: the kinds of steps and triggers without
    /// the fields beside them. Default false
    pub short: Option<bool>,
}

pub async fn schema(_ctx: CallCtx, _call: Call, params: SchemaParams) -> Result<Value, CepError> {
    let version = params.version.unwrap_or_else(|| tables::VERSION.to_string());
    if !tables::VERSIONS.contains(&version.as_str()) {
        return Err(typed(code::INVALID_PARAMS, "unknown_version", format!("`{version}` is not a format this release reads"), json!({ "versions": tables::VERSIONS })));
    }
    let schema = if params.short.unwrap_or(false) { json_schema::short_schema() } else { json_schema::automation_schema() };
    Ok(json!({ "version": version, "versions": tables::VERSIONS, "formats": ["json", "yaml"], "schema": schema }))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidateParams {
    /// The automation as JSON. Send `automation`, or `text` with `format`
    pub automation: Option<Value>,
    /// The automation as JSON or YAML text
    pub text: Option<String>,
    /// The format of `text`
    pub format: Option<FormatName>,
    /// Validate a saved automation of the project instead
    pub name: Option<String>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

fn report_value(report: &Report) -> Value {
    serde_json::to_value(report).unwrap_or_default()
}

pub async fn validate(ctx: CallCtx, call: Call, params: ValidateParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), false).await?;
    let (automation, expected) = match params.name {
        Some(name) => {
            let file = common::find(&store, &name)?;
            match file.automation {
                Ok(automation) => (automation, Some(file.name)),
                Err(problem) => return Ok(json!({ "valid": false, "problems": [problem] })),
            }
        }
        None => match given(params.automation, params.text, params.format)? {
            Given::Parsed { automation, .. } => (automation, None),
            Given::Broken(problem) => return Ok(json!({ "valid": false, "problems": [problem] })),
        },
    };
    let catalog = service.snapshot().await;
    Ok(report_value(&validate::validate(&automation, expected.as_deref(), &catalog)))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveParams {
    /// The automation as JSON. Send `automation`, or `text` with `format`
    pub automation: Option<Value>,
    /// The automation as JSON or YAML text (YAML comments are kept)
    pub text: Option<String>,
    /// The format of `text`
    pub format: Option<FormatName>,
    /// Replace an automation of the same name; default false
    pub overwrite: Option<bool>,
    /// The user accepted `permissions_needed` from the last answer
    pub permissions_confirmed: Option<bool>,
    /// The places of folders that are links, as `folders_lead_to` of the last answer gave them: the user saw them
    pub folders_lead_to: Option<Map<String, Value>>,
    /// Turn its triggers on after saving (default true)
    pub enable: Option<bool>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

pub async fn save(ctx: CallCtx, call: Call, params: SaveParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), true).await?;
    let (automation, text, format) = match given(params.automation, params.text, params.format)? {
        Given::Parsed { automation, text, format } => (automation, text, format),
        Given::Broken(problem) => return Err(common::invalid_automation(&[problem])),
    };
    let catalog = service.snapshot().await;
    let report = validate::validate(&automation, None, &catalog);
    if !report.valid {
        return Err(common::invalid_automation(&report.problems));
    }
    let name = automation["name"].as_str().unwrap_or_default().to_string();
    let (path, wanted, file) = {
        let _guard = store::lock();
    if let Some(existing) = store.find_inner(&name).map_err(|error| common::io("cannot read automations", error))? {
        if !params.overwrite.unwrap_or(false) {
            return Err(typed(code::CONFLICT, "automation_exists", format!("an automation named {name} exists in this project; send overwrite: true to replace it"), json!({ "path": common::display(&existing.path) })));
        }
        owner_confirms(&call, &format!("replace the automation file {}", common::display(&existing.path)))?;
    }
    // What the user must have confirmed: what the file lists, and what its steps use
    let wanted = permissions::merge(automation.get("permissions").unwrap_or(&Value::Null), &report.permissions_needed);
    let confirmed = store.settings_inner(&name).map_err(|error| common::io("cannot read automation settings", error))?["permissions"].clone();
    let kept = if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &confirmed, Some(&store.project)) {
        if !params.permissions_confirmed.unwrap_or(false) {
            let why = "the automation needs permissions the owner has not confirmed; show permissions_needed to the owner and save again with permissions_confirmed: true";
            return Err(common::ask_user(&call, open, why, json!(report.permissions_missing), &confirmed, &store.project));
        }
        confirm(&call, &format!("the automation {name}"), &wanted, &confirmed, &store.project, params.folders_lead_to.as_ref())?
    } else {
        narrowed(wanted.clone(), &confirmed)
    };
    let covered = automation.get("permissions").is_some_and(|p| permissions::covers(p, &wanted));
    let text = if covered { text } else { store::with_permissions(&text, format, &automation, &wanted) };
    let path = store.save_inner(&name, format, &text).map_err(|e| common::io("cannot write the automation file", e))?;
    let enabled = params.enable.unwrap_or(true);
    let switched_off = store.settings_inner(&name).map_err(|error| common::io("cannot read automation settings", error))?["disabled_triggers"].clone();
    store.set_settings_inner(&name, &json!({ "enabled": enabled, "permissions": kept, "hash": report.hash, "disabled_triggers": switched_off, "project": store.project_text(), "made_by": call.principal.user })).map_err(|e| common::io("cannot keep the automation's settings", e))?;
    crate::runs::belongs(&store.scope_text(), &name, &call.principal.user).map_err(|e| common::io("cannot keep the automation's settings", e))?;
        let file = store.find_inner(&name).map_err(|error| common::io("cannot read automations", error))?.ok_or_else(|| common::not_found(&name))?;
        (path, wanted, file)
    };
    crate::triggers::sync(&service, &store.project_text(), &name, false).await;
    // `permission_needed` is answered by this save: the file now lists what was confirmed
    let warnings: Vec<_> = report.problems.iter().filter(|p| !p.is_error() && p.code != "permission_needed").cloned().collect();
    tracing::info!("Automation: saved {name} at {}", path.display());
    Ok(json!({ "automation": common::summary(&service, &call.principal.user, &store, &file, Some(warnings.len()))?, "permissions": wanted, "problems": warnings }))
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Both,
    Text,
    Definition,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetParams {
    /// The automation's name
    pub name: String,
    /// What to return besides the summary (default both)
    #[serde(rename = "as")]
    pub view: Option<View>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

pub async fn get(ctx: CallCtx, call: Call, params: GetParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), false).await?;
    let file = common::find(&store, &params.name)?;
    let warnings = match &file.automation {
        Ok(automation) => Some(validate::validate(automation, Some(&file.name), &service.snapshot().await).problems.iter().filter(|p| !p.is_error()).count()),
        Err(_) => None,
    };
    let view = params.view.unwrap_or(View::Both);
    let mut out = json!({ "automation": common::summary(&service, &call.principal.user, &store, &file, warnings)?, "format": file.format.as_str() });
    if view != View::Definition {
        out["text"] = json!(file.text);
    }
    if view != View::Text {
        out["definition"] = file.automation.clone().unwrap_or(Value::Null);
    }
    Ok(out)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListParams {
    /// Only enabled, or only disabled automations
    pub enabled: Option<bool>,
    /// Only automations with this `meta.tags` entry
    pub tag: Option<String>,
    /// Words matched against names and descriptions
    pub query: Option<String>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

pub async fn list(ctx: CallCtx, call: Call, params: ListParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), false).await?;
    let words: Vec<String> = params.query.as_deref().unwrap_or_default().split_whitespace().map(str::to_lowercase).collect();
    let summaries: Vec<Value> = store
        .list().map_err(|error| common::io("cannot read automations", error))?
        .iter()
        .map(|file| common::summary(&service, &call.principal.user, &store, file, None))
        .collect::<Result<_, CepError>>()?;
    let automations: Vec<Value> = summaries.into_iter()
        .filter(|s| params.enabled.is_none_or(|e| s["enabled"] == json!(e)))
        .filter(|s| params.tag.as_ref().is_none_or(|t| s["tags"].as_array().is_some_and(|tags| tags.iter().any(|x| x == t))))
        .filter(|s| {
            let text = format!("{} {}", s["name"].as_str().unwrap_or_default(), s["description"].as_str().unwrap_or_default()).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .collect();
    Ok(json!({ "automations": automations }))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveParams {
    /// The automation's name
    pub name: String,
    /// Keep the run records (default false)
    pub keep_runs: Option<bool>,
    /// Cancel runs in progress first (default false)
    pub cancel_runs: Option<bool>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
    /// `bin` or `permanent`: how the file goes; without it the setting `delete.mode` counts. The runs
    /// always go permanently
    #[serde(default)]
    pub mode: Option<deletion::Mode>,
}

/// How the files of the automations of `scope` go, known before anybody is asked or a run is stopped. In a database there is no file to put back, and the
/// file of another person never goes into the bin of this machine's user (`own`).
fn how(scope: &str, mode: Option<DeleteMode>) -> Result<(Option<DeleteMode>, bool), CepError> {
    let storage = |error: String| CepError::unavailable("automation_storage", error);
    let project = crate::records::record_project_id(scope).map_err(|error| storage(error.to_string()))?;
    if !records::files_primary("automation", &format!("{project}/")).map_err(|error| storage(error.to_string()))? {
        if mode == Some(DeleteMode::Bin) {
            return Err(deletion::failure(DeleteError::NoBin("the automations of this project are kept in a database".into()), "automation_storage"));
        }
        return Ok((Some(DeleteMode::Permanent), true));
    }
    let found = cluaiz_agents::workspace::projects::Projects::shared().get(&project).map_err(|error| storage(error.to_string()))?;
    let own = found.is_none_or(|found| found.project.owner() == cluaiz_agents::memory::directory::LOCAL_USER);
    if !own && mode == Some(DeleteMode::Bin) {
        return Err(deletion::failure(DeleteError::NoBin("the project belongs to another person than the user of this machine".into()), "automation_storage"));
    }
    Ok((mode, own))
}

pub async fn remove(ctx: CallCtx, call: Call, params: RemoveParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), true).await?;
    let _guard = store::lock();
    let file = common::find_inner(&store, &params.name)?;
    let (mode, own) = how(&store.scope_text(), params.mode.map(Into::into))?;
    let project = store.project_text();
    let running = service.running(&project, &file.name);
    let cancelled = if running.is_empty() {
        0
    } else if params.cancel_runs.unwrap_or(false) {
        service.cancel_automation(&project, &file.name)
    } else {
        return Err(typed(code::CONFLICT, "automation_running", format!("{} run(s) of {} are going; send cancel_runs: true to stop them", running.len(), file.name), json!({ "runs": running })));
    };
    owner_confirms(&call, &format!("delete the automation file {}", common::display(&file.path)))?;
    let mut went = DeleteMode::Permanent;
    store.remove_inner(&file, |path| {
        went = cluaiz_core::delete_with(path, mode, own, cluaiz_core::remove_permanent)?;
        Ok(())
    }).map_err(|error| deletion::failure(error, "automation_storage"))?;
    service.triggers.stop(&store.scope_text(), &file.name);
    store.forget_inner(&file.name).map_err(|error| common::io("cannot remove automation state", error))?;
    let mut removed = 0;
    if !params.keep_runs.unwrap_or(false) {
        for run in journal::list_runs(&service.paths, Some(&file.name)).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.into_iter().filter(|r| r.project == project && r.status.is_finished()) {
            service.paths.0.remove(&run.key()).map_err(|error| common::io("cannot delete automation run", error))?;
            removed += 1;
        }
        if journal::list_runs(&service.paths, Some(&file.name)).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.iter().all(|r| r.project != project) {
            crate::runs::forget_automation(&store.scope_text(), &file.name).map_err(|error| common::io("cannot delete automation session", error))?;
        }
    }
    Ok(json!({ "removed": file.name, "project": common::display(&store.project), "runs_removed": removed, "runs_cancelled": cancelled, "went": went.as_str() }))
}
