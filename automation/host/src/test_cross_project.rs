use super::*;
use cluaiz_agents::memory::directory;
use cluaiz_agents::workspace::projects::Projects;
use cluaiz_automation::{format::Format, host::RunInfo};
use serde_json::json;

#[tokio::test]
async fn bilateral_grants_rename_revocation_and_deletion() -> anyhow::Result<()> {
    let root = match std::env::var_os("CLUAIZ_CROSS040_ROOT") {
        Some(root) => std::path::PathBuf::from(root),
        None => {
            let root = std::env::temp_dir().join(format!("cross040-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("home"))?;
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["cross_project::test_cross_project::bilateral_grants_rename_revocation_and_deletion", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join("home")).env("CLUAIZ_PORT", "8011")
                .env("CLUAIZ_CROSS040_ROOT", &root).output()?;
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return Ok(());
        }
    };
    assert_eq!(std::env::var_os("CLUAIZ_HOME"), Some(root.join("home").into_os_string()));
    directory::ensure_user(directory::LOCAL_USER)?;
    let state = std::sync::Arc::new(cluaiz_api::boot::boot());
    let service = crate::service::get(&state);
    let projects = Projects::shared();
    let source = projects.create("u_owner", "source", None)?;
    let destination = projects.create("u_owner", "destination", None)?;
    let source_id = &source.project.id;
    let target_id = &destination.project.id;
    let from = service.store_at(source_id)?;
    let to = service.store_at(target_id)?;
    let text = "{\"automation\":\"cluaiz.automation/1\",\"name\":\"same\",\"steps\":[]}";
    from.save("same", Format::Json, text)?;
    to.save("same", Format::Json, text)?;
    let grants = json!({"projects":[target_id]});
    let accepts = json!({"run_from":[source_id]});
    let parent = json!({"project":source_id,"automation":"same","ancestors":[{"project":source_id,"automation":"same"}]});
    assert!(authorize(&service, "u_owner", source_id, "same", target_id, "same", &grants, &parent).is_err());
    from.set_settings("same", &json!({"permissions":grants}))?;
    to.set_settings("same", &json!({"permissions":accepts}))?;
    assert!(authorize(&service, "u_owner", source_id, "same", target_id, "same", &grants, &parent).is_ok());
    let run = RunInfo { user:None, automation:"same".into(), project:to.project_text(), project_id:Some(target_id.clone()),
        run_id:"run_cross040".into(), permissions:accepts.clone(), folder:None, files:None };
    assert!(check_run(&service, &run, &parent).is_ok());
    let old_local_parent = json!({"project":destination.work_dir,"automation":"older-local-parent"});
    assert!(check_run(&service, &run, &old_local_parent).is_ok(), "legacy same-project parent paths remain local");
    let renamed = projects.update(target_id, destination.project.revision, Some("renamed"), None)?;
    assert_eq!(renamed.project.id, *target_id);
    assert!(check_run(&service, &run, &parent).is_ok());
    to.set_settings("same", &json!({"permissions":{}}))?;
    assert!(check_run(&service, &run, &parent).is_err(), "destination revocation after wait");
    service.store_at(target_id)?.set_settings("same", &json!({"permissions":accepts}))?;
    from.set_settings("same", &json!({"permissions":{}}))?;
    assert!(check_run(&service, &run, &parent).is_err(), "source revocation after wait");
    from.set_settings("same", &json!({"permissions":grants}))?;
    let cycle = json!({"ancestors":[{"project":target_id,"automation":"same"}]});
    assert!(authorize(&service, "u_owner", source_id, "same", target_id, "same", &grants, &cycle).is_err());
    directory::save_org(&directory::Org { id:"org_cross040".into(), name:"fixture".into(),
        owner:directory::LOCAL_USER.into(), ..Default::default() })?;
    let mut user = directory::ensure_user(directory::LOCAL_USER)?;
    user.active_org = Some("org_cross040".into());
    directory::save_user(&user)?;
    assert!(check_run(&service, &run, &parent).is_ok(), "both projects stay in their organisation when the user opens another");
    let foreign = projects.create("u_owner", "foreign", None)?.project.id;
    let there = service.store_at(&foreign)?;
    there.save("same", Format::Json, text)?;
    there.set_settings("same", &json!({"permissions":accepts}))?;
    let to_foreign = json!({"projects":[foreign]});
    let refused = authorize(&service, "u_owner", source_id, "same", &foreign, "same", &to_foreign, &parent).unwrap_err();
    assert_eq!(refused.message, "Cross-organisation runs are not allowed");
    user.active_org = None;
    directory::save_user(&user)?;
    let mut personal = directory::org(&directory::personal_org(directory::LOCAL_USER))?.ok_or_else(||anyhow::anyhow!("Missing fixture organisation"))?;
    personal.deleting_after = Some(chrono::Utc::now().to_rfc3339());
    directory::save_org(&personal)?;
    assert!(check_run(&service,&run,&parent).is_err(),"pending organisation deletion revokes child execution");
    personal.deleting_after = None;
    directory::save_org(&personal)?;
    assert!(check_run(&service,&run,&parent).is_ok());
    projects.remove(target_id)?;
    assert!(check_run(&service, &run, &parent).is_err());
    Ok(())
}
