//! Protected HTTP calls use the run's project, never the globally open workspace.
//! An exact, one-use owner approval is required even for a credential-bearing read.
use crate::engine::EngineDoor;
use cluaiz_agents::plugins::http;
use cluaiz_automation::{host::RunInfo, permissions, AutomationError, Kind};
use serde_json::{json, Value};

pub fn protected(method: &str, params: &Value) -> bool {
    method == "tools.call" && params["kind"] == "plugin" && params["name"] == "http-request"
        && http::protected(&params["input"])
}

fn error(kind: Kind, message: impl Into<String>) -> AutomationError { AutomationError::new(kind, message) }

pub fn permitted(run: &RunInfo, params: &Value) -> Result<(), AutomationError> {
    if params["fn"] != "http_request" || !permissions::allows_tool(&run.permissions, "plugin:http-request/http_request")
        || !permissions::allows_scope(&run.permissions, "exec") {
        return Err(error(Kind::Permission, "Protected HTTP needs the confirmed HTTP tool and exec scope"));
    }
    if params.as_object().is_none_or(|map| map.keys().any(|key| !matches!(key.as_str(), "kind" | "name" | "fn" | "input"))) {
        return Err(error(Kind::InvalidInput, "Unexpected protected HTTP call field"));
    }
    Ok(())
}

fn scope(run: &RunInfo, input: &Value) -> Result<Option<http::connection::Scope>, AutomationError> {
    let scope = if http::needs_project(input) {
        let id = run.project_id.as_deref().ok_or_else(|| error(Kind::Permission, "Registered automation project required"))?;
        let project = cluaiz_agents::workspace::projects::Projects::shared().get(id)
            .map_err(|_| error(Kind::Unavailable, "Cannot resolve automation project"))?
            .ok_or_else(|| error(Kind::Permission, "Automation project no longer exists"))?;
        if input.get("file").is_some() {
            let principal = crate::engine::principal(run, &project.work_dir);
            let root = project.work_dir.canonicalize().map_err(|_| error(Kind::Unavailable, "Cannot resolve upload root"))?;
            if !principal.within_roots(&root) { return Err(error(Kind::Permission, "Upload root needs a confirmed folder grant")); }
        }
        Some(http::connection::Scope::owner(&project.work_dir, crate::chats::run_user(run) == cluaiz_cep::LOCAL_USER)
            .map_err(|_| error(Kind::Permission, "Protected HTTP requires an authorised project in the active organisation"))?)
    } else { None };
    Ok(scope)
}

pub async fn execute(door: &EngineDoor, run: &RunInfo, params: &Value) -> Result<Value, AutomationError> {
    permitted(run, params)?;
    let input = &params["input"];
    let scope = scope(run, input)?;
    http::check(input, scope.as_ref()).map_err(|_| error(Kind::Permission, "HTTP input or connection is not allowed in this project"))?;
    let target = http::description(input).map_err(|_| error(Kind::InvalidInput, "Invalid HTTP request"))?;
    let principal = format!("automation:{}:{}", run.project_id.as_deref().unwrap_or(&run.project), run.run_id);
    let bound = json!({"project":run.project_id,"run_id":run.run_id,"call":params});
    let digest = cluaiz_cep::approval::params_digest(&bound);
    let approvals = &door.state.cep.shared().approvals;
    let approval = approvals.request_for(&principal, "plugin:http-request", digest, &target, None);
    let answer = door.wait_for(&approval.id, Some(&approval.expires_at)).await;
    if !answer.is_some_and(|answer| answer.approved)
        || !approvals.consume(&approval.id, &principal, "plugin:http-request", digest) {
        return Err(error(Kind::ApprovalRejected, "The owner did not approve this exact HTTP call"));
    }
    // Source and destination grants may have changed while the owner was deciding.
    crate::approval::recheck(door,run)?;
    let scope = self::scope(run, input)?;
    http::check(input, scope.as_ref()).map_err(|_| error(Kind::Permission, "HTTP connection changed during approval"))?;
    let result = http::execute_scoped(input.clone(), scope).await
        .map_err(|_| error(Kind::Tool, "Protected HTTP request failed; inspect the request status before retrying a write"))?;
    serde_json::from_str(&result).map_err(|_| error(Kind::Tool, "HTTP plugin returned invalid JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_confirmed_exact_http_calls_reach_the_approval_path() {
        let mut run = RunInfo { user:None, automation:"fixture".into(), project:"fixture".into(), project_id:Some("fixture".into()),
            run_id:"run_fixture".into(), permissions:json!({}), folder:None, files:None };
        let mut params = json!({"kind":"plugin","name":"http-request","fn":"http_request","input":{"url":"https://example.org/","method":"DELETE"}});
        assert!(protected("tools.call", &params));
        assert!(!protected("fs.write", &params));
        assert!(permitted(&run, &params).is_err());
        run.permissions = json!({"tools":["plugin:http-request/http_request"],"scopes":["exec"]});
        assert!(permitted(&run, &params).is_ok());
        params["_meta"] = json!({"approval":"forged"});
        assert!(permitted(&run, &params).is_err());
    }
}
