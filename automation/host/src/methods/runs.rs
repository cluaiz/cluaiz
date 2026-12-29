//! `automations.run`, `automations.runs`, `automations.run_get` (docs/automation/methods/).

use super::common::{self, confirm, typed};
use crate::service::{self, concurrency, Launch};
use cluaiz_api::cep::CallCtx;
use cluaiz_automation::journal::{self, RunRecord};
use cluaiz_automation::permissions;
use cluaiz_automation::run::{prepare_inputs, RunRequest};
use cluaiz_automation::validate;
use cluaiz_cep::error as code;
use cluaiz_cep::{Call, CepError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum RunConcurrency {
    Parallel,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunParams {
    /// The saved automation to run
    pub name: Option<String>,
    /// An unsaved automation to run instead (testing from an editor)
    pub automation: Option<Value>,
    /// For an inline `automation`: the user accepts its permissions
    pub permissions_confirmed: Option<bool>,
    /// The places of folders that are links, as `folders_lead_to` of the last answer gave them: the user saw them
    pub folders_lead_to: Option<Map<String, Value>>,
    /// The run's inputs, checked against the automation's `inputs`
    pub inputs: Option<Value>,
    /// Sample trigger data for a test; default `{ kind: "manual" }`
    pub trigger: Option<Value>,
    /// No side effects (default false)
    pub dry_run: Option<bool>,
    /// Step id → output to use instead of running that step
    pub mocks: Option<Map<String, Value>>,
    /// `parallel` runs even if another run of this automation is going
    pub concurrency: Option<RunConcurrency>,
    /// Report `step.output_delta` events for model steps (default false)
    pub stream: Option<bool>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

pub async fn run(ctx: CallCtx, call: Call, params: RunParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let store = common::store(&service, &call.principal.user, params.project.as_deref(), true).await?;
    let catalog = service.snapshot().await;
    let (automation, project, expected, confirmed, folder) = match (params.name, params.automation) {
        (Some(name), None) => {
            let file = common::find(&store, &name)?;
            let automation = file.automation.clone().map_err(|problem| common::invalid_automation(&[problem]))?;
            let confirmed = store.settings(&file.name).map_err(|error| common::io("cannot read automation settings", error))?["permissions"].clone();
            (automation, store.project_text(), Some(file.name), confirmed, file.path.parent().map(std::path::PathBuf::from))
        }
        (None, Some(automation)) => (automation, store.project_text(), None, Value::Null, Some(store.dir())),
        _ => return Err(CepError::invalid_params("send `name` (a saved automation) or `automation` (an unsaved one), not both", vec![], None)),
    };
    let report = validate::validate(&automation, expected.as_deref(), &catalog);
    if !report.valid {
        return Err(common::invalid_automation(&report.problems));
    }
    let granted = if expected.is_some() {
        if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &confirmed, Some(&store.project)) {
            return Err(typed(code::CONFLICT, "permissions_unconfirmed", open.message("the automation asks for permissions the owner has not confirmed (it was changed outside Automation, or never saved with automations.save); save it again with automations.save"), json!({ "permissions_needed": open.wanted, "permissions_confirmed": confirmed })));
        }
        confirmed
    } else {
        let wanted = permissions::merge(automation.get("permissions").unwrap_or(&Value::Null), &report.permissions_needed);
        if !params.permissions_confirmed.unwrap_or(false) {
            return Err(typed(code::CONFLICT, "permissions_unconfirmed", "an unsaved automation runs only with permissions_confirmed: true", json!({ "permissions_needed": wanted })));
        }
        confirm(&call, "an unsaved automation", &wanted, &Value::Null, &store.project, params.folders_lead_to.as_ref())?
    };
    let inputs = params.inputs.unwrap_or(Value::Null);
    prepare_inputs(&automation, &inputs).map_err(|error| typed(code::INVALID_PARAMS, "invalid_input", error.message, error.details))?;
    if params.stream.unwrap_or(false) {
        tracing::info!("automations.run: stream is accepted; step.output_delta events are not built yet");
    }
    let mode = if params.concurrency == Some(RunConcurrency::Parallel) { "parallel".to_string() } else { concurrency(&automation) };
    let mut trigger = params.trigger.unwrap_or_else(|| json!({ "kind": "manual" }));
    if let Some(map) = trigger.as_object_mut() {
        map.entry("kind").or_insert(json!("manual"));
        map.entry("by").or_insert(json!(if call.principal.owner { "cep" } else { call.principal.id.as_str() }));
    }
    let launch = Launch {
        automation,
        project,
        permissions: granted,
        inputs,
        trigger,
        dry_run: params.dry_run.unwrap_or(false),
        mocks: params.mocks.unwrap_or_default(),
        mode,
        principal: call.principal.id.clone(),
        parent: Value::Null,
        folder,
        // Not saved: it is the caller's own
        owner: expected.is_none().then(|| call.principal.user.clone()),
        made_by: Some(call.principal.user.clone()),
    };
    let launched = service.launch(service.runner(catalog), launch)?;
    Ok(json!({ "task": launched.task, "run_id": launched.run_id, "status": launched.status }))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunsParams {
    /// One automation (default every automation)
    pub name: Option<String>,
    /// Only runs of this project, by its id from `projects.list` (default every project)
    pub project: Option<String>,
    /// Only runs of the personal automations: those in the current folder, which `automations.list`
    /// gives without `project` (default false: every project); not with `project`
    pub personal: Option<bool>,
    /// Only these statuses
    pub status: Option<Vec<String>>,
    /// Only runs created at or after this time
    pub since: Option<String>,
    /// Runs per page, 1–200 (default 20)
    pub limit: Option<u32>,
    /// The `next` cursor of the previous page
    pub after: Option<String>,
}

pub async fn runs(ctx: CallCtx, call: Call, params: RunsParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let list = select_runs(&service, &call.principal.user, &params).await?;
    let limit = params.limit.unwrap_or(20).clamp(1, 200) as usize;
    let mut list = list;
    let next = (list.len() > limit).then(|| list[limit - 1].run_id.clone());
    list.truncate(limit);
    Ok(json!({ "runs": list, "next": next }))
}

/// The runs `params` asks for, newest first, from the `after` cursor on (not yet cut to `limit`)
pub(crate) async fn select_runs(service: &service::Service, user: &str, params: &RunsParams) -> Result<Vec<RunRecord>, CepError> {
    let personal = params.personal.unwrap_or(false);
    if personal && params.project.is_some() {
        return Err(CepError::invalid_params("send `personal` or `project`, not both", vec![json!({ "path": "personal", "message": "not with project" })], None));
    }
    let store = match (&params.name, &params.project) {
        (None, None) if !personal => None,
        _ => Some(common::store(service, user, params.project.as_deref(), false).await?),
    };
    if let (Some(name), Some(store)) = (&params.name, &store) {
        if store.find(name).map_err(|error| common::io("cannot read automations", error))?.is_none() && journal::list_runs(&service.paths, Some(name)).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.is_empty() {
            return Err(common::not_found(name));
        }
    }
    let since = params.since.as_deref().and_then(cluaiz_automation::expr::values::parse_time);
    let all = journal::list_runs(&service.paths, params.name.as_deref()).map_err(|error| common::io("cannot read automation runs", error))?;
    let mut list: Vec<RunRecord> = common::seen_by(user, all)?
        .into_iter()
        .filter(|r| (params.project.is_none() && !personal) || store.as_ref().is_some_and(|store| cluaiz_automation::journal::project_key(&r.project) == cluaiz_automation::journal::project_key(&store.project_text())))
        .filter(|r| params.status.as_ref().is_none_or(|wanted| wanted.iter().any(|w| serde_json::to_value(r.status).ok() == Some(json!(w)))))
        .filter(|r| since.is_none_or(|s| cluaiz_automation::expr::values::parse_time(&r.created_at).is_some_and(|c| c >= s)))
        .collect();
    if let Some(after) = &params.after {
        if let Some(at) = list.iter().position(|r| &r.run_id == after) {
            list.drain(..=at);
        }
    }
    Ok(list)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunGetParams {
    /// The run
    pub run_id: String,
    /// Include step records (default true)
    pub steps: Option<bool>,
    /// Include inputs and outputs in step records (default true)
    pub io: Option<bool>,
    /// Only this step's records (all its items)
    pub step: Option<String>,
    /// Step records per page, 1–1000 (default 200)
    pub limit: Option<u32>,
    /// Cursor from the previous page
    pub after: Option<String>,
}

pub async fn run_get(ctx: CallCtx, call: Call, params: RunGetParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let run = common::run_of(&service, &call.principal.user, &params.run_id)?;
    let (automation, trigger) = journal::run_start(&service.paths, &run).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.unwrap_or_default();
    let mut out = json!({ "run": run, "trigger": trigger });
    if params.steps.unwrap_or(true) {
        let journal = journal::read_journal(&service.paths, &run).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?;
        let mut records: Vec<Value> = journal.finished.iter().filter_map(|r| serde_json::to_value(r).ok()).collect();
        for step in &journal.unfinished {
            let status = if run.status.is_finished() { "unknown" } else { "running" };
            records.push(json!({ "id": step.id, "place": step.place, "kind": step.kind, "item": step.item, "status": status }));
        }
        if let Some(step) = &params.step {
            records.retain(|r| r["id"] == json!(step));
            if records.is_empty() {
                let known = automation.to_string().contains(&format!("\"id\":\"{step}\""));
                if !known {
                    return Err(typed(code::NOT_FOUND, "step_not_found", format!("`{step}` is not a step of this run's automation"), json!({})));
                }
            }
        }
        if !params.io.unwrap_or(true) {
            for record in &mut records {
                if let Some(map) = record.as_object_mut() {
                    map.remove("input");
                    map.remove("output");
                }
            }
        }
        let start = params.after.as_deref().and_then(|a| a.parse::<usize>().ok()).unwrap_or(0).min(records.len());
        let limit = params.limit.unwrap_or(200).clamp(1, 1000) as usize;
        let page: Vec<Value> = records.iter().skip(start).take(limit).cloned().collect();
        let next = (start + limit < records.len()).then(|| (start + limit).to_string());
        out["steps"] = json!(page);
        out["next"] = json!(next);
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AutomationVersion {
    /// The automation as the earlier run had it
    Original,
    /// The automation file as it is now
    Current,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RerunParams {
    /// The earlier run (any status but queued, running or waiting)
    pub run_id: String,
    /// The step id to start from
    pub from: String,
    /// Which automation to run (default current)
    pub automation_version: Option<AutomationVersion>,
    /// Replace the run's inputs
    pub inputs: Option<Value>,
}

pub async fn rerun_from(ctx: CallCtx, call: Call, params: RerunParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let earlier = common::run_of(&service, &call.principal.user, &params.run_id)?;
    let (original, earlier_trigger) = journal::run_start(&service.paths, &earlier).map_err(|error| crate::methods::common::io("cannot read automation runs", error))?.ok_or_else(|| CepError::unavailable("automation_storage", "the run's first event cannot be read"))?;
    if !earlier.status.is_finished() {
        return Err(typed(code::CONFLICT, "run_not_finished", format!("run {} is still {:?}; cancel it or wait for it", earlier.run_id, earlier.status).to_lowercase(), json!({})));
    }
    // Its project, which must also let the caller start something
    let store = match &earlier.project_id {
        Some(project) => common::store(&service, &call.principal.user, Some(project), true).await?,
        None => service.store_at(&earlier.project).map_err(|error| common::io("cannot open automation project", error))?,
    };
    let file = store.find(&earlier.automation).map_err(|error| common::io("cannot read automations", error))?;
    let automation = match params.automation_version.unwrap_or(AutomationVersion::Current) {
        AutomationVersion::Original => original,
        AutomationVersion::Current => file.as_ref().ok_or_else(|| common::not_found(&earlier.automation))?.automation.clone().map_err(|problem| common::invalid_automation(&[problem]))?,
    };
    let catalog = service.snapshot().await;
    let report = validate::validate(&automation, Some(&earlier.automation), &catalog);
    if !report.valid {
        return Err(common::invalid_automation(&report.problems));
    }
    let confirmed = store.settings(&earlier.automation).map_err(|error| common::io("cannot read automation settings", error))?["permissions"].clone();
    if let Some(open) = service::unconfirmed(&automation, &report.permissions_needed, &confirmed, Some(&store.project)) {
        return Err(typed(code::CONFLICT, "permissions_unconfirmed", open.message("the automation asks for permissions the owner has not confirmed; save it again with automations.save"), json!({ "permissions_needed": open.wanted })));
    }
    let inputs = params.inputs.unwrap_or_else(|| earlier.inputs.clone());
    prepare_inputs(&automation, &inputs).map_err(|error| typed(code::INVALID_PARAMS, "invalid_input", error.message, error.details))?;
    let mut trigger = if earlier_trigger.is_object() { earlier_trigger } else { json!({ "kind": "manual" }) };
    trigger["by"] = json!("rerun");
    let mode = concurrency(&automation);
    let request = RunRequest {
        automation,
        project: earlier.project.clone(),
        permissions: confirmed,
        inputs,
        trigger,
        dry_run: false,
        mocks: Map::new(),
        run_id: journal::new_run_id(),
        task_id: None,
        parent: earlier.parent.clone(),
        rerun_of: json!(earlier.run_id),
        folder: file.as_ref().and_then(|f| f.path.parent().map(std::path::PathBuf::from)),
        // An automation that is not saved is run again as its caller's own
        owner: Some(if file.is_some() { service.saver(&earlier.project, &earlier.automation).map_err(|error| common::io("cannot read automation settings", error))? } else { call.principal.user.clone() }),
        made_by: Some(call.principal.user.clone()),
    };
    let runner = service.runner(catalog);
    let created = runner.rerun(request, &earlier, &params.from).map_err(|error| match error.kind.as_str() {
        "not_found" => typed(code::NOT_FOUND, "step_not_found", error.message, json!({})),
        _ => CepError::unavailable("automation_storage", error.message),
    })?;
    let run_id = created.run_id().to_string();
    let task = service.start(runner, created, &call.principal.id, &mode)?;
    Ok(json!({ "task": task, "run_id": run_id, "rerun_of": earlier.run_id, "from": params.from }))
}

#[cfg(test)]
#[path = "test_personal_runs.rs"]
mod test_personal_runs;
