//! What lies in a project is in the project's organisation, whichever one the user has open.
use crate::{service, Automation};
use anyhow::{anyhow, ensure, Context, Result};
use cluaiz_agents::memory::{directory, store_for};
use cluaiz_api::cep::{extensions, CallCtx};
use cluaiz_cep::{envelope, Principal};
use serde_json::{json, Value};
use std::sync::Arc;

const NAME: &str = "test_project_org::an_automation_stays_in_its_projects_organisation";

#[tokio::test(flavor = "multi_thread")]
async fn an_automation_stays_in_its_projects_organisation() -> Result<()> {
    if std::env::var_os("CLUAIZ_PROJECT_ORG").is_none() {
        // A process of its own: the home and the installed extensions are the same for a whole process
        let home = std::env::temp_dir().join(format!("project-org-{}", uuid::Uuid::new_v4().simple()));
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([NAME, "--exact", "--nocapture"])
            .envs([("CLUAIZ_HOME", home.as_os_str()), ("CLUAIZ_PORT", "8011".as_ref()), ("CLUAIZ_PROJECT_ORG", "1".as_ref())])
            .output()?;
        let _ = std::fs::remove_dir_all(&home);
        ensure!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return Ok(());
    }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    directory::ensure_user(directory::LOCAL_USER)?;
    let state = Arc::new(cluaiz_api::boot::boot());
    let call = |method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, Arc::new(Principal::owner()), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    let make = |name: &'static str| async move {
        let id = call("projects.create", json!({ "name": name })).await?["id"].as_str().context("project")?.to_string();
        let automation = json!({ "automation": "cluaiz.automation/1", "name": "daily", "steps": [{ "set": { "value": 2 } }] });
        call("automations.save", json!({ "project": id, "automation": automation, "permissions_confirmed": true })).await?;
        anyhow::Ok(id)
    };
    let shared = state.cep.shared().clone();
    let run = |project: String| {
        let shared = shared.clone();
        async move {
            let started = call("automations.run", json!({ "name": "daily", "project": project })).await?;
            let task = started["task"]["task_id"].as_str().context("task")?.to_string();
            let done = shared.tasks.result("owner", &task, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
            ensure!(done["status"] == "succeeded", "{done}");
            anyhow::Ok(())
        }
    };
    let mine = make("Mine").await?;
    run(mine.clone()).await?;
    call("orgs.create", json!({ "name": "Team" })).await?;
    call("users.switch", json!({ "org_id": "org_team" })).await?;
    run(mine.clone()).await.context("Personal's automation while the team is open")?;
    let chat = call("sessions.create", json!({ "project_id": mine })).await?;
    assert_eq!(chat["org_id"], "org_u_owner", "a chat made in Personal's project: {chat}");
    let teams = make("Teams").await?;
    run(teams.clone()).await?;
    call("users.switch", json!({ "org_id": "org_u_owner" })).await?;
    run(teams.clone()).await.context("the team's automation while Personal is open")?;
    for (project, org) in [(mine, "org_u_owner"), (teams, "org_team")] {
        let found = call("projects.get", json!({ "id": project })).await?;
        assert_eq!((&found["owner"], &found["org_id"]), (&json!("u_owner"), &json!(org)));
        let runs = call("automations.runs", json!({ "project": project })).await?;
        assert_eq!(runs["runs"].as_array().map(Vec::len), Some(2), "{runs}");
        let id = crate::runs::automation_session(&service::get(&state).store_at(&project)?.scope_text(), "daily");
        assert_eq!(store_for(&id).header(&id)?.context("session")?.org_id.as_deref(), Some(org));
    }
    Ok(())
}
