use super::*;
use super::super::backends::config::{self, StorageConfig};
use serde_json::json;

#[test]
fn native_directory_copy_preserves_metadata_rules_and_extra_fields() -> Result<()> {
    if !super::super::test_home::run("memory::directory::copy_tests::native_directory_copy_preserves_metadata_rules_and_extra_fields")? { return Ok(()); }
    let home = super::super::memory_root();
    std::fs::create_dir_all(&home)?;
    let url = format!("sqlite:{}", home.join("directory-copy.db").to_string_lossy().replace('\\',"/"));
    let settings: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url}},"default":{"primary":"db"}}))?;
    settings.save()?;
    let user = "{\"id\":\"u_copy\", \"name\":\"Copy\",\"future\":{\"preserve\":true}}\n";
    let org = "{\"id\":\"org_u_copy\", \"owner\":\"u_copy\",\"future\":[1,2]}\n";
    let rules = "---\nLiteral native instructions\n---\n";
    merge_native("user", "u_copy", "org_u_copy", user)?;
    merge_native("org", "org_u_copy", "org_u_copy", org)?;
    merge_native("org_rules", "org_u_copy", "org_u_copy", rules)?;
    assert!(config::named_store("db")?.records("user")?.is_empty());
    assert!(self::user("u_copy")?.is_none());
    assert!(self::org("org_u_copy")?.is_none());
    let snapshots = ["user", "org", "org_rules"].into_iter().map(|kind| Ok((kind,native_records(kind)?))).collect::<Result<Vec<_>>>()?;
    assert_eq!(snapshots[0].1, vec![("u_copy".into(),"org_u_copy".into(),user.into())]);
    assert_eq!(snapshots[1].1, vec![("org_u_copy".into(),"org_u_copy".into(),org.into())]);
    assert_eq!(snapshots[2].1, vec![("org_u_copy".into(),"org_u_copy".into(),rules.into())]);
    let other = home.join("other-native-root");
    TEST_ROOT.with(|root| *root.borrow_mut()=Some(other));
    for (kind, rows) in snapshots {
        for (id, org, body) in rows { merge_native(kind,&id,&org,&body)?; }
    }
    assert_eq!(std::fs::read_to_string(users_dir().join("u_copy/user.json"))?, user);
    assert_eq!(std::fs::read_to_string(org_dir("org_u_copy").join("org.json"))?, org);
    assert_eq!(native_records("org_rules")?[0].2, rules);
    merge_native("org_rules", "org_u_copy", "org_u_copy", "")?;
    assert_eq!(native_records("org_rules")?[0].2, "");
    std::fs::remove_file(org_dir("org_u_copy").join("AGENTS.md"))?;
    assert_eq!(native_records("org_rules")?[0].2, "");
    TEST_ROOT.with(|root| *root.borrow_mut()=None);
    println!("Native user/org/rules round trip kept exact JSON bytes and extra fields with a different database primary");
    Ok(())
}

#[test]
fn native_directory_copy_rejects_identity_corruption_and_orphan_rules() -> Result<()> {
    if !super::super::test_home::run("memory::directory::copy_tests::native_directory_copy_rejects_identity_corruption_and_orphan_rules")? { return Ok(()); }
    assert!(native_records("unknown").is_err());
    assert!(merge_native("user", "../escape", "org_bad", "{}").is_err());
    assert!(merge_native("org_rules", "org_missing", "org_missing", "orphan").is_err());
    let org = r#"{"id":"org_copy","owner":"u_copy"}"#;
    merge_native("org", "org_copy", "org_copy", org)?;
    merge_native("org_rules", "org_copy", "org_copy", "keep")?;
    for (kind,id,tag,body) in [("user","u_copy","wrong",r#"{"id":"u_copy"}"#),("org","org_copy","org_copy",r#"{"id":"org_other","owner":"u_copy"}"#),("org_rules","org_copy","wrong","replace")] {
        assert!(merge_native(kind,id,tag,body).is_err());
    }
    assert_eq!(std::fs::read_to_string(org_home("org_copy").context("home")?.join(".agents/AGENTS.md"))?,"keep");
    assert!(merge_native("org_rules","org_copy","org_copy",&"x".repeat(MAX_RULES_BYTES+1)).is_err());
    std::fs::write(org_dir("org_copy").join("org.json"), r#"{"id":"other","owner":"u_copy"}"#)?;
    assert!(native_records("org").is_err());
    assert!(native_records("org_rules").is_err());
    std::fs::write(org_dir("org_copy").join("org.json"), "broken JSON")?;
    assert!(native_records("org").is_err());
    Ok(())
}
