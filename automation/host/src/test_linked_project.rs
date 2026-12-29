use super::*;
use anyhow::{Context, Result};
use cluaiz_agents::workspace::{projects::Projects, same_file};
use cluaiz_automation::{format::Format, journal::{Paths, RunRecord}, store::Store};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

const NAME: &str = "runs::linked_tests::linked_project_automations_stay_out_of_the_user_folder";

/// A linked project keeps the user's folder clean: its automation files go to the project's
/// workspace folder, and it is found by its folder or by its id.
#[test]
fn linked_project_automations_stay_out_of_the_user_folder() -> Result<()> {
    let Ok(root) = std::env::var("CLUAIZ_LINKED_AUTOMATION_ROOT") else {
        // Projects are kept under CLUAIZ_HOME: run once more in a home of its own
        let root = std::env::temp_dir().join(format!("cluaiz-linked-automation-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("home"))?;
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([NAME, "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", root.join("home"))
            .env("CLUAIZ_LINKED_AUTOMATION_ROOT", &root)
            .output()?;
        let _ = std::fs::remove_dir_all(&root);
        assert!(output.status.success(), "{} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return Ok(());
    };
    let user = PathBuf::from(root).join("user-code");
    std::fs::create_dir_all(&user)?;
    let (found, _) = Projects::shared().link("u_owner", &user, Some("code"), None)?;
    assert!(!same_file(&found.folder, &found.work_dir));
    let paths = Paths(Arc::new(SessionRuns));
    let store = Store::new(paths.clone(), &found.work_dir)?;
    assert!(same_file(&store.project, &user));
    let saved = store.save("news", Format::Yaml, "automation: cluaiz.automation/1\nname: news\nsteps: []\n")?;
    assert!(saved.starts_with(found.folder.join(".agents").join("automations")), "{}", saved.display());
    assert!(!user.join(".agents").exists(), "the user's folder got a .agents folder");
    let by_id = Store::new(paths, std::path::Path::new(&found.project.id))?;
    assert_eq!(by_id.list()?.into_iter().map(|file| file.name).collect::<Vec<_>>(), ["news"]);

    // A run keeps the automation's folder inside the workspace folder
    let mut record: RunRecord = serde_json::from_value(json!({"run_id":"run_linked","automation":"news","project":store.project_text(),"hash":"fixture","status":"queued","trigger":{},"inputs":{},"outputs":null,"error":null,"waiting_for":null,"created_at":chrono::Utc::now().to_rfc3339(),"started_at":null,"finished_at":null,"running_ms":0,"steps_done":0,"task_id":null,"parent":null,"rerun_of":null,"dry_run":false}))?;
    record.folder = Some(store.dir().to_string_lossy().into_owned());
    current_folder(&mut record, &found.work_dir, &found.folder)?;
    assert_eq!(record.folder.as_deref(), Some(store.dir().to_string_lossy().as_ref()));

    let file = store.find("news")?.context("saved automation")?;
    store.remove(&file)?;
    assert!(store.list()?.is_empty());
    Ok(())
}
