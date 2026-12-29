use super::*;
use anyhow::{Context, Result};
use cluaiz_agents::memory::{store_for, HeaderChange};
use cluaiz_agents::workspace::projects::Projects;

#[test]
fn an_organisation_goes_and_its_projects_stay() -> Result<()> {
    if std::env::var_os("CLUAIZ_ORG_REMOVAL").is_none() {
        let home = tempfile::tempdir()?;
        let reply = std::process::Command::new(std::env::current_exe()?)
            .args(["cep::methods::orgs::removal_tests::an_organisation_goes_and_its_projects_stay", "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", home.path()).env("CLUAIZ_PORT", "8011").env("CLUAIZ_ORG_REMOVAL", "1").output()?;
        assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        return Ok(());
    }
    let mut user = directory::ensure_user(directory::LOCAL_USER)?;
    directory::save_org(&Org { id: "org_team".into(), owner: directory::LOCAL_USER.into(), ..Default::default() })?;
    user.active_org = Some("org_team".into());
    directory::save_user(&user)?;
    let project = Projects::shared().create(directory::LOCAL_USER, "Plan", None)?.project.id;
    for (id, project) in [("s_in", Some(project.clone())), ("s_out", None)] {
        store_for(id).set_header(id, HeaderChange { owner: Some(Some(directory::LOCAL_USER.into())), org_id: Some(Some("org_team".into())), project_id: Some(project), ..Default::default() })?;
    }
    let after = directory::mark_deleting("org_team")?.deleting_after.context("date")?;
    let after = chrono::DateTime::parse_from_rfc3339(&after)?.with_timezone(&chrono::Utc);
    assert!(remove_due_orgs(after - chrono::Duration::hours(1)).is_empty());
    assert_eq!(remove_due_orgs(after + chrono::Duration::hours(1)), [("org_team".to_string(), 1)]);
    assert!(directory::org("org_team")?.is_none());
    assert_eq!(Projects::shared().get(&project)?.context("project")?.project.org(), "org_u_owner");
    let chat = store_for("s_in").header("s_in")?.context("the chat of the project")?;
    assert_eq!(directory::org_of(&chat), "org_u_owner");
    assert!(store_for("s_out").header("s_out")?.is_none());
    Ok(())
}
