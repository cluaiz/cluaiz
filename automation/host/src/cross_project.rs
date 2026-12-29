//! Bilateral nested-run grants. Projects keep separate credentials and permissions.
use crate::service::Service;
use cluaiz_agents::memory::directory;
use cluaiz_automation::{host::RunInfo, permissions, AutomationError, Kind};
use serde_json::Value;

fn denied(message: &str) -> AutomationError { AutomationError::new(Kind::Permission, message) }
fn unavailable(error: impl std::fmt::Display) -> AutomationError { AutomationError::new(Kind::Unavailable, error.to_string()) }

fn names(value: &Value, field: &str, id: &str) -> bool {
    value[field].as_array().is_some_and(|list| list.iter().any(|v| v.as_str() == Some(id)))
}

/// The organisation of a project that may take part in a cross-project run of `user`
fn project(id: &str, user: &str) -> Result<String, AutomationError> {
    if id.is_empty() || id.len() > 128 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return Err(denied("Use a registered project id for a cross-project run"));
    }
    let found = cluaiz_agents::workspace::projects::Projects::shared().get(id).map_err(unavailable)?;
    let org = found.ok_or_else(|| denied("Cross-project run project no longer exists"))?.project.org();
    let org = directory::org(&org).map_err(unavailable)?.ok_or_else(|| denied("Organisation no longer exists"))?;
    if org.deleting_after.is_some() { return Err(denied("Organisation pending deletion cannot run cross-project automations")); }
    if !directory::manages(&org.id, user).map_err(unavailable)? { return Err(denied("Project owner membership required")); }
    Ok(org.id)
}

fn grants(source: &Value, destination: &Value, source_id: &str, target_id: &str) -> Result<(), AutomationError> {
    if !names(source, "projects", target_id) || !names(destination, "run_from", source_id) {
        return Err(denied("Cross-project run needs source projects permission and destination run_from opt-in"));
    }
    Ok(())
}

pub fn authorize(service: &Service, user: &str, source: &str, source_name: &str, target: &str, name: &str, granted: &Value, parent: &Value) -> Result<(), AutomationError> {
    if parent["ancestors"].as_array().is_some_and(|a| a.iter().any(|p| p["project"] == target && p["automation"] == name)) {
        return Err(denied("Nested automation cycle rejected"));
    }
    if source == target { return Ok(()); }
    if project(source, user)? != project(target, user)? { return Err(denied("Cross-organisation runs are not allowed")); }
    let from = service.store_at(source).map_err(unavailable)?;
    let to = service.store_at(target).map_err(unavailable)?;
    if from.find(source_name).map_err(unavailable)?.is_none() || to.find(name).map_err(unavailable)?.is_none() {
        return Err(denied("Cross-project automation no longer exists"));
    }
    let source_settings = from.settings(source_name).map_err(unavailable)?;
    let target_settings = to.settings(name).map_err(unavailable)?;
    grants(granted, &target_settings["permissions"], source, target)?;
    grants(&source_settings["permissions"], &target_settings["permissions"], source, target)
}

pub fn check_run(service: &Service, run: &RunInfo, parent: &Value) -> Result<(), AutomationError> {
    let Some(source) = parent["project"].as_str() else { return Ok(()) };
    let source_scope = crate::service::project_scope(source);
    let source = source_scope.as_str();
    let target = run.project_id.as_deref().unwrap_or(&run.project);
    if source == target { return Ok(()); }
    let source_name = parent["automation"].as_str().ok_or_else(|| denied("Missing parent automation"))?;
    let user = crate::chats::run_user(run);
    project(source, &user)?;
    let source_settings = service.store_at(source).map_err(unavailable)?.settings(source_name).map_err(unavailable)?;
    authorize(service, &user, source, source_name, target, &run.automation, &source_settings["permissions"], parent)?;
    let settings = service.store_at(target).map_err(unavailable)?.settings(&run.automation).map_err(unavailable)?;
    if !permissions::covers(&settings["permissions"], &run.permissions) {
        return Err(denied("Child automation permissions were revoked"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn both_exact_grants_are_required() {
        let source = json!({"projects":["target"]});
        let target = json!({"run_from":["source"]});
        assert!(grants(&source, &target, "source", "target").is_ok());
        assert!(grants(&json!({}), &target, "source", "target").is_err());
        assert!(grants(&source, &json!({}), "source", "target").is_err());
        assert!(grants(&json!({"projects":["*"]}), &target, "source", "target").is_err());
        assert!(grants(&source, &json!({"run_from":["other"]}), "source", "target").is_err());
    }
}

#[cfg(test)]
#[path = "test_cross_project.rs"]
mod test_cross_project;
