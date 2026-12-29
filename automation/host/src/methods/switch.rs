//! `automations.enable` and `automations.disable`: an automation's triggers on or off (docs/automation/methods/).

use super::common::{self, confirm};
use crate::service;
use crate::triggers;
use cluaiz_api::cep::CallCtx;
use cluaiz_automation::validate;
use cluaiz_cep::{Call, CepError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnableParams {
    /// The automation's name
    pub name: String,
    /// The user accepts the permissions the file asks for
    pub permissions_confirmed: Option<bool>,
    /// The places of folders that are links, as `folders_lead_to` of the last answer gave them: the user saw them
    pub folders_lead_to: Option<Map<String, Value>>,
    /// Only these trigger ids (default all)
    pub triggers: Option<Vec<String>>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DisableParams {
    /// The automation's name
    pub name: String,
    /// Also cancel runs in progress (default false)
    pub cancel_running: Option<bool>,
    /// Only these trigger ids (default all)
    pub triggers: Option<Vec<String>>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

/// Trigger ids switched off one by one, as kept in the automation's settings
fn switched_off(settings: &Value) -> Vec<String> {
    settings["disabled_triggers"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default()
}

fn known_ids(automation: &Value, asked: &[String]) -> Result<(), CepError> {
    let ids: Vec<String> = cluaiz_automation::trigger::specs(automation).into_iter().map(|s| s.id).collect();
    match asked.iter().find(|id| !ids.contains(id)) {
        Some(id) => Err(CepError::invalid_params(format!("the automation has no trigger `{id}`; its triggers are {}", ids.join(", ")), vec![json!({ "path": "triggers", "message": "unknown trigger id" })], None)),
        None => Ok(()),
    }
}

pub async fn enable(ctx: CallCtx, call: Call, params: EnableParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = crate::methods::common::store(&service, &call.principal.user, params.project.as_deref(), true).await?;
    let catalog = service.snapshot().await;
    let file = {
    let _guard = cluaiz_automation::store::lock();
    let file = common::find_inner(&store, &params.name)?;
    let automation = file.automation.clone().map_err(|problem| common::invalid_automation(&[problem]))?;
    let report = validate::validate(&automation, Some(&file.name), &catalog);
    if !report.valid {
        return Err(common::invalid_automation(&report.problems));
    }
    let mut settings = store.settings_inner(&file.name).map_err(|error| common::io("cannot read automation settings", error))?;
    if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &settings["permissions"], Some(&store.project)) {
        if !params.permissions_confirmed.unwrap_or(false) {
            let why = "the file asks for permissions the owner has not confirmed; show them and call again with permissions_confirmed: true";
            return Err(common::ask_user(&call, open, why, json!(report.permissions_missing), &settings["permissions"], &store.project));
        }
        let kept = confirm(&call, &format!("the automation {}", file.name), &open.wanted, &settings["permissions"], &store.project, params.folders_lead_to.as_ref())?;
        settings["permissions"] = kept;
    }
    let mut off = switched_off(&settings);
    match &params.triggers {
        Some(ids) => {
            known_ids(&automation, ids)?;
            off.retain(|id| !ids.contains(id));
        }
        None => off.clear(),
    }
    settings["enabled"] = json!(true);
    settings["project"] = json!(store.project_text());
    settings["disabled_triggers"] = json!(off);
    settings["hash"] = json!(report.hash);
    store.set_settings_inner(&file.name, &settings).map_err(|e| common::io("cannot keep the automation's settings", e))?;
    file
    };
    triggers::sync(&service, &store.project_text(), &file.name, false).await;
    let summary = common::summary(&service, &call.principal.user, &store, &file, None)?;
    Ok(json!({ "triggers": summary["triggers"], "automation": summary }))
}

pub async fn disable(ctx: CallCtx, call: Call, params: DisableParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = crate::methods::common::store(&service, &call.principal.user, params.project.as_deref(), true).await?;
    let file = {
    let _guard = cluaiz_automation::store::lock();
    let file = common::find_inner(&store, &params.name)?;
    let mut settings = store.settings_inner(&file.name).map_err(|error| common::io("cannot read automation settings", error))?;
    match &params.triggers {
        Some(ids) => {
            if let Ok(automation) = &file.automation {
                known_ids(automation, ids)?;
            }
            let mut off = switched_off(&settings);
            off.extend(ids.iter().filter(|id| !off.contains(id)).cloned().collect::<Vec<_>>());
            settings["disabled_triggers"] = json!(off);
        }
        None => settings["enabled"] = json!(false),
    }
    store.set_settings_inner(&file.name, &settings).map_err(|e| common::io("cannot keep the automation's settings", e))?;
    file
    };
    triggers::sync(&service, &store.project_text(), &file.name, false).await;
    let cancelled = if params.cancel_running.unwrap_or(false) { service.cancel_automation(&store.project_text(), &file.name) } else { 0 };
    Ok(json!({ "automation": common::summary(&service, &call.principal.user, &store, &file, None)?, "runs_cancelled": cancelled }))
}
