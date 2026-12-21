//! What the `automations.*` methods share: names and scopes, reading an automation from params, automation
//! summaries, typed errors, and the user's confirmation of permissions.

use crate::service::Service;
use cluaiz_automation::format::{parse_text, Format};
use cluaiz_automation::journal;
use cluaiz_automation::problem::Problem;
use cluaiz_automation::store::{AutomationFile, Store};
use cluaiz_cep::error as code;
use cluaiz_cep::{Call, CepError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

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
/// (the default workspace when none is chosen)
pub async fn store(service: &Service, project: Option<&str>) -> Result<Store, CepError> {
    let Some(project) = project else { return service.store().await.map_err(|error| io("cannot open automation project", error)) };
    let known = !std::path::Path::new(project).is_absolute() && cluaiz_agents::workspace::projects::Projects::shared().get(project).map_err(|error| CepError::unavailable("automation_storage", error.to_string()))?.is_some();
    if !known {
        return Err(typed(code::NOT_FOUND, "project_not_found", format!("there is no project with id {project}"), json!({ "project": project })));
    }
    service.store_at(project).map_err(|error| io("cannot open automation project", error))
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

/// The summary of `automations.get`, `automations.list` and `automations.save`
pub fn summary(service: &Service, store: &Store, file: &AutomationFile, warnings: Option<usize>) -> Result<Value, CepError> {
    let settings = store.settings(&file.name).map_err(|error| io("cannot read automation settings", error))?;
    let mut out = json!({
        "name": file.name,
        "project": display(&store.project),
        "path": display(&file.path),
        "format": file.format.as_str(),
        "enabled": settings["enabled"].as_bool().unwrap_or(false),
        "updated_at": file.modified.map(time_text),
    });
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
    let last = journal::list_runs(&service.paths, Some(&file.name)).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.into_iter().find(|r| r.project == store.project_text());
    out["last_run"] = last.map(|r| json!({ "run_id": r.run_id, "status": r.status, "finished_at": r.finished_at })).unwrap_or(Value::Null);
    Ok(out)
}
