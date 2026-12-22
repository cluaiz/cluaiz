//! Recheck current source/destination grants after an owner decision.
use crate::{engine::EngineDoor, cross_project};
use cluaiz_automation::{host::RunInfo, permissions, AutomationError, Kind};

pub fn recheck(door: &EngineDoor, run: &RunInfo) -> Result<(),AutomationError> {
    let error = |kind,message|AutomationError::new(kind,message);
    let service = crate::service::get(&door.state);
    let parent = cluaiz_automation::journal::find_run(&service.paths,&run.run_id)
        .map_err(|_|error(Kind::Unavailable,"Cannot recheck automation history"))?
        .ok_or_else(||error(Kind::Permission,"Automation run no longer exists"))?.parent;
    cross_project::check_run(&service,run,&parent)?;
    let current = service.store_at(run.project_id.as_deref().unwrap_or(&run.project))
        .and_then(|store|store.settings(&run.automation))
        .map_err(|_|error(Kind::Unavailable,"Cannot recheck automation grants"))?;
    if !permissions::covers(&current["permissions"],&run.permissions) {
        return Err(error(Kind::Permission,"Automation permissions changed during approval"));
    }
    Ok(())
}
