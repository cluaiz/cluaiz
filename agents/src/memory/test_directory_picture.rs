use super::*;
use super::super::backends::config::{self, StorageConfig};
use serde_json::json;

const PNG: &str = "data:image/png;base64,iVBORw0KGgo=";
const WEBP: &str = "data:image/webp;base64,UklGRg==";

fn sent(picture: Option<&str>) -> Option<Option<String>> {
    Some(picture.map(str::to_string))
}

#[test]
fn a_picture_is_a_record_beside_the_user() -> Result<()> {
    if !super::super::test_home::run("memory::directory::picture_tests::a_picture_is_a_record_beside_the_user")? { return Ok(()); }
    assert_eq!(picture("u_sita")?, None);
    let first = change_profile("u_sita", Some("Sita".into()), sent(Some(PNG)))?;
    let version = first.picture.clone().context("version")?;
    assert_eq!(picture("u_sita")?, Some((version.clone(), PNG.to_string())));
    assert!(!std::fs::read_to_string(user_dir("u_sita").join("user.json"))?.contains("base64"), "the user record stays small");
    let named = change_profile("u_sita", Some("Sita Devi".into()), None)?;
    assert_eq!((named.name.as_str(), named.picture), ("Sita Devi", Some(version.clone())));
    let second = change_profile("u_sita", None, sent(Some(WEBP)))?;
    assert!(second.name == "Sita Devi" && second.picture.is_some_and(|new| new != version));
    for wrong in ["data:image/svg+xml;base64,PHN2Zz4=", "data:image/gif;base64,R0lGODlh", "https://example.com/a.png", "data:image/pngx;base64,AA=="] {
        assert!(change_profile("u_sita", Some("Wrong".into()), sent(Some(wrong))).is_err(), "{wrong}");
    }
    assert_eq!(user("u_sita")?.context("user")?.name, "Sita Devi", "a refused change saves nothing");
    change_profile("u_sita", None, sent(None))?;
    assert!(picture("u_sita")?.is_none() && !user_dir("u_sita").join("picture.txt").exists());
    change_profile("u_sita", None, sent(None))?;
    // One that is left over is not shown
    std::fs::write(user_dir("u_sita").join("picture.txt"), PNG)?;
    assert!(picture("u_sita")?.is_none());
    Ok(())
}

#[test]
fn a_picture_follows_the_primary_store_and_the_copy() -> Result<()> {
    if !super::super::test_home::run("memory::directory::picture_tests::a_picture_follows_the_primary_store_and_the_copy")? { return Ok(()); }
    let home = super::super::memory_root();
    std::fs::create_dir_all(&home)?;
    change_profile("u_file", Some("File".into()), sent(Some(PNG)))?;
    let url = format!("sqlite:{}", home.join("pictures.db").to_string_lossy().replace('\\', "/"));
    let settings: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url}},"default":{"primary":"db"}}))?;
    settings.save()?;
    change_profile("u_sita", None, sent(Some(WEBP)))?;
    // As another Engine on this database sees it, which has no file of it
    std::fs::remove_dir_all(user_dir("u_sita"))?;
    assert_eq!(picture("u_sita")?.context("picture")?.1, WEBP);
    change_profile("u_sita", None, sent(None))?;
    // A delete waits in the queue of the store; a read of a record sends the queue first
    assert!(records::get("user_picture", "u_sita")?.is_none());
    assert!(config::named_store("db")?.record("user_picture", "u_sita")?.is_none());

    // The files of this home go to a database and into another home; a user without a picture has no row
    assert_eq!(native_records("user_picture")?, vec![("u_file".to_string(), "org_u_file".to_string(), PNG.to_string())]);
    let report = super::super::backends::copy_records::copy_records("files", "db")?;
    assert_eq!(report["copied"]["user_picture"], 1, "{report}");
    assert_eq!(picture("u_file")?.context("copied picture")?.1, PNG);
    std::fs::remove_file(user_dir("u_file").join("picture.txt"))?;
    super::super::backends::copy_records::copy_records("db", "files")?;
    assert_eq!(native_records("user_picture")?.len(), 1);
    for (id, org, body) in [("u_gone", "org_u_gone", PNG), ("u_file", "org_u_sita", PNG), ("u_file", "org_u_file", "data:image/svg+xml;base64,PHN2Zz4=")] {
        assert!(merge_native("user_picture", id, org, body).is_err(), "{id} {org}");
    }
    Ok(())
}

#[test]
fn colleagues_see_a_picture_when_the_person_came_in_themselves() -> Result<()> {
    if !super::super::test_home::run("memory::directory::picture_tests::colleagues_see_a_picture_when_the_person_came_in_themselves")? { return Ok(()); }
    for id in ["u_sita", "u_ravi", "u_zed"] { change_profile(id, None, sent(Some(PNG)))?; }
    save_org(&Org { id: "org_trap".into(), owner: "u_zed".into(), members: vec![Member::new("u_sita", "member"), Member::new("u_ravi", "viewer")], ..Default::default() })?;
    assert!(may_see_picture("u_sita", "u_sita")? && !may_see_picture("u_zed", "u_gone")?);
    assert!(!may_see_picture("u_zed", "u_sita")? && !may_see_picture("u_ravi", "u_sita")?, "only added by somebody");
    assert!(may_see_picture("u_sita", "u_zed")?, "it is his organisation");
    note_joined("u_sita", "org_trap")?;
    assert!(may_see_picture("u_zed", "u_sita")? && may_see_picture("u_ravi", "u_sita")? && !may_see_picture("u_other", "u_sita")?);
    let mut org = org("org_trap")?.context("org")?;
    org.members.retain(|member| member.user != "u_sita");
    save_org(&org)?;
    assert!(!may_see_picture("u_zed", "u_sita")? && !may_see_picture("u_sita", "u_zed")?, "no longer colleagues");
    Ok(())
}
