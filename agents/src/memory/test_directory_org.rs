use super::*;

const PNG: &str = "data:image/png;base64,iVBORw0KGgo=";

#[test]
fn a_logo_and_the_teams_go_with_the_copy_and_the_end_of_an_organisation() -> Result<()> {
    if !super::super::test_home::run("memory::directory::organisation_tests::a_logo_and_the_teams_go_with_the_copy_and_the_end_of_an_organisation")? { return Ok(()); }
    ensure_user("u_sita")?;
    let mut team = Team::new("Design".into());
    team.users.push("u_sita".into());
    save_org(&Org { id: "org_acme".into(), owner: "u_sita".into(), teams: vec![team.clone()], ..Default::default() })?;
    assert!(OrgPicture::Logo.set("org_acme", Some("data:image/svg+xml;base64,AA==")).is_err());
    let saved = OrgPicture::Logo.set("org_acme", Some(PNG))?;
    assert_eq!(OrgPicture::Logo.read("org_acme")?, Some((saved.logo.context("version")?, PNG.to_string())));
    assert_eq!(OrgPicture::Banner.read("org_acme")?, None);
    assert!(!std::fs::read_to_string(org_dir("org_acme").join("org.json"))?.contains("base64"), "the record stays small");

    // Only an organisation with a logo has a row of it, and the row comes back as it was
    let rows = native_records("org_logo")?;
    assert_eq!(rows, vec![("org_acme".to_string(), "org_acme".to_string(), PNG.to_string())]);
    std::fs::remove_file(org_dir("org_acme").join("logo.png"))?;
    merge_native("org_logo", "org_acme", "org_acme", PNG)?;
    assert!(merge_native("org_logo", "org_acme", "org_other", PNG).is_err());
    assert_eq!(native_records("org_logo")?, rows);

    let list = vec![team.id.clone()];
    assert!(listed(&list, "org_acme", "u_sita")? && !listed(&list, "org_gone", "u_sita")? && !listed(&list, "org_acme", "u_ravi")?);
    // A team that still names somebody who is out of the organisation gives them nothing
    let refused = change_org("org_acme", |org| { org.name = "Changed".into(); Err::<(), _>("no") })?;
    assert!(refused.is_some_and(|result| result.is_err()) && org("org_acme")?.is_some_and(|org| org.name.is_empty()));
    change_org("org_acme", |org| { org.teams[0].users.push("u_ravi".into()); anyhow::Ok(()) })?.context("organisation")??;
    assert!(!listed(&list, "org_acme", "u_ravi")?);
    assert!(change_org("org_gone", |_| anyhow::Ok(()))?.is_none());

    remove_org("org_acme")?;
    assert!(OrgPicture::Logo.read("org_acme")?.is_none() && !org_dir("org_acme").exists() && !org_home("org_acme").context("home")?.exists());
    Ok(())
}

#[test]
fn an_organisation_has_its_folders_and_a_team_is_written_once() -> Result<()> {
    if !super::super::test_home::run("memory::directory::organisation_tests::an_organisation_has_its_folders_and_a_team_is_written_once")? { return Ok(()); }
    // As 0.4.0 left it: instructions beside the record, and no work folder
    let old = org_dir("org_old").join("AGENTS.md");
    std::fs::create_dir_all(org_dir("org_old"))?;
    std::fs::write(org_dir("org_old").join("org.json"), r#"{"id":"org_old","name":"Old","owner":"u_sita","members":[{"user":"u_ravi","role":"member"}]}"#)?;
    std::fs::write(&old, "Answer in English.")?;
    make_homes();
    let home = org_home("org_old").context("home")?;
    assert_eq!((org_rules("org_old")?, old.exists()), ("Answer in English.".into(), false));
    for made in ["CLUAIZ.md", ".agents/rules", ".agents/skills", ".agents/agents", ".agents/automations", ".agents/memory", "users/u_sita/.agents/AGENTS.md", "users/u_ravi/.agents/AGENTS.md", "projects", ".artifact"] {
        assert!(home.join(made).exists(), "{made}");
    }
    std::fs::write(home.join("CLUAIZ.md"), "Ours")?;
    make_homes();
    assert_eq!(std::fs::read_to_string(home.join("CLUAIZ.md"))?, "Ours", "what is there stays");

    let mut team = Team::new("Website".into());
    (team.task, team.lead, team.users, team.projects) = ("The shop".into(), Some("u_ravi".into()), vec!["u_ravi".into()], vec!["prj_1".into()]);
    change_org("org_old", |org| { org.teams.push(team.clone()); anyhow::Ok(()) })?.context("organisation")??;
    let file = home.join("teams").join(&team.id).join("team.json");
    assert!(file.is_file() && file.with_file_name(".agents").join("AGENTS.md").is_file());
    assert!(!std::fs::read_to_string(org_dir("org_old").join("org.json"))?.contains(&team.id), "the organisation's record does not repeat the team");
    assert_eq!(org("org_old")?.context("organisation")?.teams, vec![team.clone()]);
    let rows = native_records("team")?;
    assert_eq!((rows.len(), rows[0].0.as_str(), rows[0].1.as_str()), (1, team.id.as_str(), "org_old"));
    assert!(org("org_old")?.context("organisation")?.team_with_project("prj_1", "u_ravi") && !org("org_old")?.context("organisation")?.team_with_project("prj_1", "u_sita"));
    // Who leaves is in no team and leads none
    change_org("org_old", |org| { org.drop_member("u_ravi"); anyhow::Ok(()) })?.context("organisation")??;
    let left = org("org_old")?.context("organisation")?.teams.remove(0);
    assert_eq!((left.users, left.lead, left.projects), (Vec::new(), None, vec!["prj_1".to_string()]));
    change_org("org_old", |org| { org.teams.clear(); anyhow::Ok(()) })?.context("organisation")??;
    assert!(!file.exists() && native_records("team")?.is_empty());
    Ok(())
}

#[test]
fn what_a_user_had_in_an_organisation_goes_when_they_have_been_out_for_long() -> Result<()> {
    if !super::super::test_home::run("memory::directory::organisation_tests::what_a_user_had_in_an_organisation_goes_when_they_have_been_out_for_long")? { return Ok(()); }
    for user in ["u_sita", "u_ravi", "u_john"] { ensure_user(user)?; }
    let settings = OrgSettings { delete_after_days: Some(7), ..Default::default() };
    save_org(&Org { id: "org_acme".into(), owner: "u_sita".into(), members: vec![Member::new("u_ravi", "member"), Member::new("u_john", "member")], settings, ..Default::default() })?;
    make_home(&org("org_acme")?.context("organisation")?)?;
    let folder = |user: &str| user_home("org_acme", user).filter(|folder| folder.exists());
    let (start, day) = (chrono::Utc::now(), chrono::Duration::days(1));
    let change = |work: fn(&mut Org)| -> Result<()> { change_org("org_acme", |org| { work(org); anyhow::Ok(()) })?.context("organisation")??; Ok(()) };
    change(|org| { org.drop_member("u_ravi"); org.drop_member("u_john"); })?;
    assert!(remove_left(start)?.is_empty() && remove_left(start + day * 6)?.is_empty());
    // One comes back in time and goes again: the days count anew
    change(|org| org.members.push(Member::new("u_john", "viewer")))?;
    assert!(remove_left(start + day * 6)?.is_empty());
    change(|org| org.drop_member("u_john"))?;
    assert_eq!(remove_left(start + day * 8)?, vec![user_home("org_acme", "u_ravi").context("folder")?]);
    assert!(folder("u_ravi").is_none() && folder("u_john").is_some() && folder("u_sita").is_some());
    assert_eq!(remove_left(start + day * 15)?.len(), 1);
    assert!(folder("u_sita").is_some());
    Ok(())
}
