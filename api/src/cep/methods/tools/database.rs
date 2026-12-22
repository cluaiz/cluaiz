//! Exact approval for the optional native database write connector.
use super::common;
use cluaiz_agents::{mcp::database, plugins::http::connection::Scope, ToolsEngine};
use cluaiz_cep::{Call, CepError};
use serde_json::Value;
use std::path::Path;

pub async fn execute(call: &Call, work: &Path, name: &str, function: Option<&str>, input: Value) -> Result<Value,CepError> {
    let scope = Scope::owner(work,call.principal.owner).map_err(common::unavailable)?;
    let dir = ToolsEngine::resolve_component_dir("mcp",name)
        .ok_or_else(||CepError::unavailable("tool_not_found","Install the database write connector"))?;
    let dir = dir.canonicalize().map_err(common::unavailable)?;
    if !call.principal.within_roots(&dir) { return Err(CepError::forbidden("roots")); }
    let database = database::Call::prepare(scope,name,function,input).map_err(common::unavailable)?;
    let digest = cluaiz_cep::approval::params_digest(&database.binding());
    let approvals = &call.shared.approvals;
    if !call.approval.as_deref().is_some_and(|id| approvals.consume(id,&call.principal.id,"tools.call",digest)) {
        let display = database.display().to_string();
        let approval = approvals.request(&call.principal.id,"tools.call",digest,&display);
        return Err(CepError::approval_required(&approval.id,"tools.call",&display,&approval.expires_at));
    }
    database.execute().await.map_err(common::unavailable)
}
