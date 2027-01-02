use super::*;
use super::super::backends::{config, config::StorageConfig};
use serde_json::json;

#[test]
fn org_rules_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_ORG_RULES_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-org-rules-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [("create", "a"), ("edit", "b"), ("delete", "a"), ("verify", "b"), ("files", "c"), ("down", "b")] {
            let reply = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::directory::rules_primary_tests::org_rules_across_two_homes", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join(home)).env("CLUAIZ_ORG_RULES_PHASE", phase).env("CLUAIZ_ORG_RULES_ROOT", &root).output()?;
            assert!(reply.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_ORG_RULES_ROOT")?);
    let mut config: StorageConfig = serde_json::from_value(json!({
        "stores":{"db":{"kind":"sql","url":format!("sqlite:{}",root.join("primary.db").to_string_lossy().replace('\\',"/"))},
            "replica":{"kind":"sql","url":format!("sqlite:{}",root.join("replica.db").to_string_lossy().replace('\\',"/"))}},
        "default":{"primary":"db","replicas":["replica"]}
    }))?;
    config.save()?;
    match phase.as_deref() {
        Some("create") => {
            save_org(&Org { id:"org_rules_test".into(), owner:LOCAL_USER.into(), ..Default::default() })?;
            set_org_rules("org_rules_test", "Rules from home A\n")?;
            assert_eq!(org_rules("org_rules_test")?, "Rules from home A\n");
            assert_eq!(std::fs::read_to_string(org_home("org_rules_test").context("home")?.join(".agents/AGENTS.md"))?, "Rules from home A\n");
        }
        Some("edit") => {
            assert!(!org_dir("org_rules_test").exists());
            assert_eq!(org_rules("org_rules_test")?, "Rules from home A\n");
            set_org_rules("org_rules_test", "Rules from home B")?;
            let encoded: serde_json::Value = serde_json::from_str(&config::record_store("replica")?.record("org_rules", "org_rules_test")?.context("replica rules")?)?;
            assert_eq!(encoded["body"], "Rules from home B");
            assert!(set_org_rules("../escape", "unsafe").is_err());
            assert!(set_org_rules("org_missing", "orphan").is_err());
            assert!(set_org_rules("org_rules_test", &"x".repeat(MAX_RULES_BYTES + 1)).is_err());
            assert_eq!(org_rules("org_rules_test")?, "Rules from home B");
        }
        Some("delete") => {
            assert_eq!(org_rules("org_rules_test")?, "Rules from home B");
            remove_org("org_rules_test")?;
            assert!(records::get_for_org("org_rules", "org_rules_test", "org_rules_test")?.is_none());
        }
        Some("verify") => {
            assert!(org_home("org_rules_test").context("home")?.join(".agents/AGENTS.md").exists());
            assert_eq!(org_rules("org_rules_test")?, "");
            assert!(set_org_rules("org_rules_test", "must not revive").is_err());
        }
        Some("files") => {
            config.default.primary = Some("files".into()); config.save()?;
            save_org(&Org { id:"org_native_rules".into(), owner:LOCAL_USER.into(), ..Default::default() })?;
            set_org_rules("org_native_rules", "Native rules")?;
            assert_eq!(org_rules("org_native_rules")?, "Native rules");
            assert!(config::named_store("files")?.record("org_rules", "org_native_rules")?.is_none());
            assert!(config::record_store("replica")?.record("org_rules", "org_native_rules")?.is_some());
            set_org_rules("org_native_rules", "")?;
            assert_eq!(org_rules("org_native_rules")?, "");
        }
        Some("down") => {
            let down: StorageConfig = serde_json::from_value(json!({"stores":{"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},"default":{"primary":"offline"}}))?;
            down.save()?;
            let before = std::fs::read(org_home("org_rules_test").context("home")?.join(".agents/AGENTS.md"))?;
            assert!(org_rules("org_rules_test").is_err());
            assert!(set_org_rules("org_rules_test", "no stale write").is_err());
            assert_eq!(std::fs::read(org_home("org_rules_test").context("home")?.join(".agents/AGENTS.md"))?, before);
        }
        _ => anyhow::bail!("Unknown organisation rules phase"),
    }
    Ok(())
}
