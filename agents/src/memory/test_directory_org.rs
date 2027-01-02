use super::*;

const PNG: &str = "data:image/png;base64,iVBORw0KGgo=";

#[test]
fn a_logo_and_the_teams_go_with_the_copy_and_the_end_of_an_organisation() -> Result<()> {
    if !super::super::test_home::run("memory::directory::organisation_tests::a_logo_and_the_teams_go_with_the_copy_and_the_end_of_an_organisation")? { return Ok(()); }
    ensure_user("u_sita")?;
    let mut team = Team::new("Design".into());
    team.members.push("u_sita".into());
    save_org(&Org { id: "org_acme".into(), owner: "u_sita".into(), teams: vec![team.clone()], ..Default::default() })?;
    assert!(OrgPicture::Logo.set("org_acme", Some("data:image/svg+xml;base64,AA==")).is_err());
    let saved = OrgPicture::Logo.set("org_acme", Some(PNG))?;
    assert_eq!(OrgPicture::Logo.read("org_acme")?, Some((saved.logo.context("version")?, PNG.to_string())));
    assert_eq!(OrgPicture::Banner.read("org_acme")?, None);
    assert!(!std::fs::read_to_string(org_dir("org_acme").join("org.json"))?.contains("base64"), "the record stays small");

    // Only an organisation with a logo has a row of it, and the row comes back as it was
    let rows = native_records("org_logo")?;
    assert_eq!(rows, vec![("org_acme".to_string(), "org_acme".to_string(), PNG.to_string())]);
    std::fs::remove_file(org_dir("org_acme").join("logo.txt"))?;
    merge_native("org_logo", "org_acme", "org_acme", PNG)?;
    assert!(merge_native("org_logo", "org_acme", "org_other", PNG).is_err());
    assert_eq!(native_records("org_logo")?, rows);

    let list = vec![team.id.clone()];
    assert!(listed(&list, "org_acme", "u_sita")? && !listed(&list, "org_gone", "u_sita")? && !listed(&list, "org_acme", "u_ravi")?);
    // A team that still names somebody who is out of the organisation gives them nothing
    let refused = change_org("org_acme", |org| { org.name = "Changed".into(); Err::<(), _>("no") })?;
    assert!(refused.is_some_and(|result| result.is_err()) && org("org_acme")?.is_some_and(|org| org.name.is_empty()));
    change_org("org_acme", |org| { org.teams[0].members.push("u_ravi".into()); anyhow::Ok(()) })?.context("organisation")??;
    assert!(!listed(&list, "org_acme", "u_ravi")?);
    assert!(change_org("org_gone", |_| anyhow::Ok(()))?.is_none());

    remove_org("org_acme")?;
    assert!(OrgPicture::Logo.read("org_acme")?.is_none() && !org_dir("org_acme").exists());
    Ok(())
}
