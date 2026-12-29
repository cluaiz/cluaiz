//! `automations.nodes` and `automations.explain` (docs/automation/methods/).

use super::common::{self, given, FormatName, Given};
use super::drafting;
use crate::service;
use cluaiz_api::cep::CallCtx;
use cluaiz_automation::ease::{self, explain};
use cluaiz_automation::validate;
use cluaiz_cep::{Call, CepError, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Tool,
    Call,
    All,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NodesParams {
    /// Only tools, only methods, or both (default)
    pub kind: Option<NodeKind>,
    /// Words matched against names and descriptions; every word must match
    pub query: Option<String>,
    /// Include input and output schemas (default true); false makes a short list
    pub schemas: Option<bool>,
    /// Include `steps`, `triggers` and `operators` (default true)
    pub catalog: Option<bool>,
    /// Include `guide`: how an automation is written, as text for a model, with these nodes (default false)
    pub guide: Option<bool>,
}

pub async fn nodes(ctx: CallCtx, _call: Call, params: NodesParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let mut nodes = service.snapshot().await.nodes();
    match params.kind.unwrap_or(NodeKind::All) {
        NodeKind::Tool => nodes.retain(|n| n["step"] == "tool"),
        NodeKind::Call => nodes.retain(|n| n["step"] == "call"),
        NodeKind::All => {}
    }
    if let Some(query) = params.query.as_deref().map(str::to_lowercase) {
        let words: Vec<&str> = query.split_whitespace().collect();
        nodes.retain(|n| {
            let text = format!("{} {} {}", n["ref"].as_str().unwrap_or_default(), n["title"].as_str().unwrap_or_default(), n["description"].as_str().unwrap_or_default()).to_lowercase();
            words.iter().all(|w| text.contains(w))
        });
    }
    let guide = params.guide.unwrap_or(false).then(|| ease::draft::guide(&nodes));
    if !params.schemas.unwrap_or(true) {
        for node in &mut nodes {
            if let Some(map) = node.as_object_mut() {
                map.remove("input_schema");
                map.remove("output_schema");
            }
        }
    }
    let mut out = json!({ "nodes": nodes });
    if let Some(guide) = guide {
        out["guide"] = json!(guide);
    }
    if params.catalog.unwrap_or(true) {
        out["steps"] = json!(ease::step_kinds());
        out["triggers"] = json!(ease::trigger_kinds());
        out["operators"] = json!(ease::operators());
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ExplainMode {
    Plain,
    Model,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExplainParams {
    /// A saved automation
    pub name: Option<String>,
    /// The automation as JSON. Send `name`, `automation`, or `text` with `format`
    pub automation: Option<Value>,
    /// The automation as JSON or YAML text
    pub text: Option<String>,
    /// The format of `text`
    pub format: Option<FormatName>,
    /// plain (default): made from the automation, no model; model: a model writes it more naturally
    pub mode: Option<ExplainMode>,
    /// For `mode: model`: the language to write in (default English)
    pub language: Option<String>,
    /// For `mode: model`: the model (default the default chat model)
    pub model: Option<String>,
    /// The project, by its id from `projects.list` (default the current folder)
    pub project: Option<String>,
}

pub async fn explain(ctx: CallCtx, call: Call, params: ExplainParams) -> Result<Value, CepError> {
    let service = service::get(&ctx.state);
    let mode = params.mode.unwrap_or(ExplainMode::Plain);
    if mode == ExplainMode::Model {
        // A model runs: the caller needs exec too
        call.principal.allow(Scope::Exec, false)?;
    }
    let (automation, expected) = match params.name {
        Some(name) => {
            let store = crate::methods::common::store(&service, &call.principal.user, params.project.as_deref(), false).await?;
            let file = common::find(&store, &name)?;
            let automation = file.automation.clone().map_err(|problem| common::invalid_automation(&[problem]))?;
            (automation, Some(file.name))
        }
        None => match given(params.automation, params.text, params.format)? {
            Given::Parsed { automation, .. } => (automation, None),
            Given::Broken(problem) => return Err(common::invalid_automation(&[problem])),
        },
    };
    let catalog = service.snapshot().await;
    let report = validate::validate(&automation, expected.as_deref(), &catalog);
    // A node that is not installed is said in the warnings; other errors make the automation unreadable
    if report.problems.iter().any(|p| p.is_error() && p.code != "unknown_node") {
        return Err(common::invalid_automation(&report.problems));
    }
    let mut plain = explain::explain(&automation, &report, &catalog);
    if let Some(list) = plain["warnings"].as_array_mut() {
        for problem in report.problems.iter().filter(|p| p.code == "unknown_node") {
            list.push(json!(format!("{}: {}", problem.path, problem.message)));
        }
    }
    if mode == ExplainMode::Plain {
        return Ok(plain);
    }
    let language = params.language.unwrap_or_else(|| "English".into());
    let door = crate::engine::EngineDoor { state: ctx.state.clone(), catalog };
    let mut talk = drafting::Talk::new(&door, params.model);
    let (out, model) = drafting::rewrite(&mut talk, plain, drafting::Language::Named(&language)).await.map_err(drafting::model_error)?;
    let mut out = out;
    out["model"] = json!(model);
    Ok(out)
}
