use super::*;
use cluaiz_agents::memory::directory;
use cluaiz_agents::workspace::projects::Projects;
use cluaiz_automation::journal::RunDir;

const NAME: &str = "methods::runs::test_personal_runs::personal_runs_are_only_the_personal_automations_runs";

fn record(run_id: &str, project: &str) -> RunRecord {
    serde_json::from_value(json!({"run_id":run_id,"automation":"same","project":project,"hash":"fixture","status":"succeeded","trigger":{},"inputs":{},"outputs":null,"error":null,"waiting_for":null,"created_at":chrono::Utc::now().to_rfc3339(),"started_at":null,"finished_at":null,"running_ms":0,"steps_done":0,"task_id":null,"parent":null,"rerun_of":null,"dry_run":false})).unwrap()
}

async fn ids(service: &service::Service, params: Value) -> Result<Vec<String>, CepError> {
    let params: RunsParams = serde_json::from_value(params).map_err(|error| CepError::invalid_params(error.to_string(), vec![], None))?;
    let mut ids: Vec<String> = select_runs(service, &params).await?.into_iter().map(|r| r.run_id).collect();
    ids.sort();
    Ok(ids)
}

/// The App's Personal list asks for `personal: true`: only the runs of the automations in the
/// current folder, not every project's runs
#[tokio::test]
async fn personal_runs_are_only_the_personal_automations_runs() -> anyhow::Result<()> {
    let root = match std::env::var_os("CLUAIZ_PERSONAL_RUNS_ROOT") {
        Some(root) => std::path::PathBuf::from(root),
        None => {
            // Projects and runs are kept under CLUAIZ_HOME: run once more in a home of its own
            let root = std::env::temp_dir().join(format!("cluaiz-personal-runs-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(root.join("home"))?;
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([NAME, "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join("home")).env("CLUAIZ_PORT", "8011")
                .env("CLUAIZ_PERSONAL_RUNS_ROOT", &root).output()?;
            let _ = std::fs::remove_dir_all(&root);
            assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return Ok(());
        }
    };
    assert_eq!(std::env::var_os("CLUAIZ_HOME"), Some(root.join("home").into_os_string()));
    directory::ensure_user(directory::LOCAL_USER)?;
    let state = std::sync::Arc::new(cluaiz_api::boot::boot());
    let service = crate::service::get(&state);
    let personal = service.store().await?;
    let project = Projects::shared().create("other", None)?;
    let other = service.store_at(&project.project.id)?;
    assert_ne!(personal.project_text(), other.project_text());
    RunDir::create(&service.paths, &record("run_aaaa0001", &personal.project_text()), &json!({}), &json!({}))?;
    RunDir::create(&service.paths, &record("run_bbbb0002", &other.project_text()), &json!({}), &json!({}))?;

    assert_eq!(ids(&service, json!({})).await.unwrap(), ["run_aaaa0001", "run_bbbb0002"], "no filter: every project");
    assert_eq!(ids(&service, json!({ "personal": true })).await.unwrap(), ["run_aaaa0001"]);
    assert_eq!(ids(&service, json!({ "personal": true, "name": "same" })).await.unwrap(), ["run_aaaa0001"]);
    assert_eq!(ids(&service, json!({ "project": project.project.id })).await.unwrap(), ["run_bbbb0002"]);
    assert!(ids(&service, json!({ "personal": true, "project": project.project.id })).await.is_err(), "personal and project together");
    Ok(())
}
