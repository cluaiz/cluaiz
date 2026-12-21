use super::*;
use anyhow::Result;
use cluaiz_automation::journal::RunRecord;
use serde_json::json;

const NAME: &str = "runs::activity_tests::a_finished_run_is_one_automation_run_activity_line";

/// A run's `run_ended` event writes one `automation_run` line (automation, status, time) to the
/// Engine's activity log; its other events write none.
#[test]
fn a_finished_run_is_one_automation_run_activity_line() -> Result<()> {
    if std::env::var_os("CLUAIZ_RUN_ACTIVITY_CHILD").is_none() {
        // The activity log is kept under CLUAIZ_HOME: run once more in a home of its own
        let home = std::env::temp_dir().join(format!("cluaiz-run-activity-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home)?;
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([NAME, "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", &home)
            .env("CLUAIZ_RUN_ACTIVITY_CHILD", "1")
            .output()?;
        let _ = std::fs::remove_dir_all(&home);
        assert!(output.status.success(), "{} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return Ok(());
    }
    let project = cluaiz_core::EnvironmentManager::current().default_workspace_dir().to_string_lossy().into_owned();
    let record: RunRecord = serde_json::from_value(json!({"run_id":"run_activity","automation":"news","project":project,"hash":"fixture","status":"succeeded","trigger":{},"inputs":{},"outputs":null,"error":null,"waiting_for":null,"created_at":chrono::Utc::now().to_rfc3339(),"started_at":null,"finished_at":null,"running_ms":1200,"steps_done":1,"task_id":null,"parent":null,"rerun_of":null,"dry_run":false}))?;
    let runs = SessionRuns;
    runs.save(&record)?;
    runs.append(&record.key(), "step_finished", json!({ "step": "fetch" }))?;
    runs.append(&record.key(), "run_ended", json!({ "status": "succeeded", "error": null }))?;
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let lines: Vec<_> = cluaiz_agents::memory::activity::day(&today)?.into_iter().filter(|line| line["kind"] == "automation_run").collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["automation"], "news");
    assert_eq!(lines[0]["status"], "succeeded");
    assert_eq!(lines[0]["ms"], 1200);
    assert_eq!(lines[0]["session"], run_session(&record.key()));
    let month = cluaiz_agents::memory::activity::month(&today[..7])?;
    assert_eq!(month["kinds"]["automation_run"], 1);
    assert_eq!(month["automations"]["news"]["actions"], 1);
    Ok(())
}
