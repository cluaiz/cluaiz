use super::*;
use crate::memory::backends::{config::StorageConfig, records};
use serde_json::json;

#[test]
fn test_directory_primary_across_two_homes() -> Result<()> {
    let mode = std::env::var("CLUAIZ_DIRECTORY_PHASE").ok();
    if mode.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-directory-primary-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [("write", "a"), ("read_edit", "b"), ("verify_delete", "a"), ("deleted", "b"), ("unavailable", "b")] {
            let result = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::directory::primary_tests::test_directory_primary_across_two_homes", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join(home)).env("CLUAIZ_DIRECTORY_PHASE", phase).env("CLUAIZ_DIRECTORY_DB_ROOT", &root).output()?;
            assert!(result.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_DIRECTORY_DB_ROOT")?);
    let url = format!("sqlite://{}", root.join("shared.db").to_string_lossy().replace('\\', "/"));
    let config: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url}},"default":{"primary":"db"}}))?;
    config.save()?;
    let shared_header = SessionHeader { owner: Some("u_a".into()), org_id: Some("org_team".into()), share: Some("org".into()), ..Default::default() };
    match mode.as_deref() {
        Some("write") => {
            for id in ["u_a", "u_b", "u_c"] { ensure_user(id)?; }
            save_org(&Org { id:"org_team".into(), owner:"u_a".into(), members:vec![Member::new("u_b", "viewer")], settings:OrgSettings {delete_after_days:Some(0),..Default::default()}, ..Default::default() })?;
            save_org(&Org { id:"org_private".into(), owner:"u_c".into(), ..Default::default() })?;
        }
        Some("read_edit") => {
            assert!(!users_dir().join("u_b/user.json").exists());
            assert_eq!(list_users()?.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["u_a", "u_b", "u_c"]);
            assert!(orgs_of("u_b")?.iter().any(|o| o.id == "org_team"));
            assert!(!orgs_of("u_b")?.iter().any(|o| o.id == "org_private"));
            assert!(may_open(&shared_header, "u_b"));
            assert!(!may_write(&shared_header, "u_b") && !may_manage(&shared_header, "u_b"));
            assert!(!may_open(&shared_header, "u_c"));
            assert!(user("u_missing")?.is_none() && org("org_missing")?.is_none());
            let mut profile = user("u_b")?.context("shared user")?;
            profile.name = "Edited in home B".into(); profile.active_org = Some("org_team".into()); save_user(&profile)?;
            assert_eq!(working_org("u_b")?, "org_team");
            mark_deleting("org_team")?;
            assert!(orgs_due(chrono::Utc::now())?.iter().any(|o| o.id == "org_team"));
            records::put("user", "u_bad", "org_u_bad", "not JSON")?;
            assert!(user("u_bad").is_err() && ensure_user("u_bad").is_err());
            assert_eq!(list_users()?.len(), 3, "the others are listed");
            assert_eq!(records::get("user", "u_bad")?.as_deref(), Some("not JSON"), "it stays as it is");
            records::delete("user", "u_bad")?;
        }
        Some("verify_delete") => {
            assert_eq!(user("u_b")?.context("updated user")?.name, "Edited in home B");
            remove_org("org_team")?;
            assert!(org("org_team")?.is_none());
            assert!(user("u_b")?.is_some());
        }
        Some("deleted") => {
            assert!(org_dir("org_team").join("org.json").exists());
            assert!(org("org_team")?.is_none());
            assert_eq!(working_org("u_b")?, "org_u_b");
            assert!(orgs_due(chrono::Utc::now())?.is_empty());
        }
        Some("unavailable") => {
            let down: StorageConfig = serde_json::from_value(json!({"stores":{"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1,"down_for_seconds":1}},"default":{"primary":"offline"}}))?;
            down.save()?;
            assert!(user("u_b").is_err() && org("org_team").is_err());
            assert!(list_users().is_err() && orgs_of("u_b").is_err());
            assert!(orgs_due(chrono::Utc::now()).is_err() && working_org("u_b").is_err());
            assert!(ensure_user("u_b").is_err());
            assert!(!may_open(&shared_header, "u_b") && !may_write(&shared_header, "u_b"));
            let listed = SessionHeader {share:Some("members".into()),members:vec!["u_b".into()],..shared_header};
            assert!(!may_write(&listed, "u_b"));
        }
        _ => anyhow::bail!("Unknown test phase"),
    }
    if mode.as_deref() != Some("unavailable") { crate::memory::backends::config::record_store("db")?.records("org")?; }
    Ok(())
}
