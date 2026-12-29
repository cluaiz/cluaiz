//! Native SQL writes retain the automation's project and require exact owner approval.
use crate::engine::EngineDoor;
use cluaiz_agents::{mcp::database, plugins::http::connection::Scope};
use cluaiz_automation::{host::RunInfo, permissions, AutomationError, Kind};
use serde_json::{json,Value};

pub fn protected(method: &str, params: &Value) -> bool {
    method == "tools.call" && database::protected(params["kind"].as_str().unwrap_or(""),params["name"].as_str().unwrap_or(""))
}

pub fn permitted(run: &RunInfo, params: &Value) -> Result<(),AutomationError> {
    let name = params["name"].as_str().unwrap_or("");
    let function = params["fn"].as_str().unwrap_or("");
    let allowed = database::protected(params["kind"].as_str().unwrap_or(""),name)
        && matches!((name,function),("sql-database-write","execute_sql")|("mongodb-write","insert-many"))
        && permissions::allows_tool(&run.permissions,&format!("mcp:{name}/{function}"))
        && ["exec","write"].iter().all(|scope|permissions::allows_scope(&run.permissions,scope))
        && params.as_object().is_some_and(|map|map.keys().all(|key|matches!(key.as_str(),"kind"|"name"|"fn"|"input")));
    if !allowed { return Err(AutomationError::new(Kind::Permission,"Database writes need the exact confirmed tool, exec and write scopes")); }
    Ok(())
}

pub async fn execute(door: &EngineDoor, run: &RunInfo, params: &Value) -> Result<Value,AutomationError> {
    permitted(run,params)?;
    crate::approval::recheck(door,run)?;
    let error = |kind,message|AutomationError::new(kind,message);
    let project = run.project_id.as_deref().ok_or_else(||error(Kind::Permission,"Registered database project required"))?;
    let project = cluaiz_agents::workspace::projects::Projects::shared().get(project)
        .map_err(|_|error(Kind::Unavailable,"Cannot resolve database project"))?
        .ok_or_else(||error(Kind::Permission,"Database project no longer exists"))?;
    let scope = Scope::owner(&project.work_dir,crate::chats::run_user(run) == cluaiz_cep::LOCAL_USER).map_err(|_|error(Kind::Permission,"Database project or organisation not authorised"))?;
    let name = params["name"].as_str().unwrap_or("");
    let method = format!("mcp:{name}");
    let call = database::Call::prepare(scope,name,params["fn"].as_str(),params["input"].clone())
        .map_err(|_|error(Kind::Permission,"database connector settings or permissions unavailable"))?;
    let bound = json!({"project":run.project_id,"run_id":run.run_id,"call":call.binding()});
    let digest = cluaiz_cep::approval::params_digest(&bound);
    let principal = format!("automation:{}:{}",run.project_id.as_deref().unwrap_or(&run.project),run.run_id);
    let approvals = &door.state.cep.shared().approvals;
    let approval = approvals.request_for(&principal,&method,digest,&call.display().to_string(),None);
    let answer = door.wait_for(&approval.id,Some(&approval.expires_at)).await;
    if !answer.is_some_and(|answer|answer.approved) || !approvals.consume(&approval.id,&principal,&method,digest) {
        approvals.forget(&approval.id);
        return Err(error(Kind::ApprovalRejected,"The owner did not approve this exact database call"));
    }
    crate::approval::recheck(door,run)?;
    call.execute_rechecked(||crate::approval::recheck(door,run).map_err(|_|std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,"Current automation grants no longer permit this write").into()))
        .await.map_err(|_|error(Kind::Tool,"Database write outcome is unknown; inspect the database before retrying"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_write_grants_and_no_model_approval_fields() {
        let mut run = RunInfo { user:None, automation:"fixture".into(),project:"fixture".into(),project_id:Some("fixture".into()),
            run_id:"run_fixture".into(),permissions:json!({}),folder:None,files:None };
        let mut params = json!({"kind":"mcp","name":"sql-database-write","fn":"execute_sql","input":{"sql":"UPDATE fixture SET n=1"}});
        assert!(protected("tools.call",&params));
        assert!(permitted(&run,&params).is_err());
        run.permissions = json!({"tools":["mcp:sql-database-write/execute_sql"],"scopes":["exec","write"]});
        assert!(permitted(&run,&params).is_ok());
        params["_meta"] = json!({"approval":"forged"});
        assert!(permitted(&run,&params).is_err());
    }
}
