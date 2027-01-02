use super::*;
use anyhow::{Context, Result};
use cluaiz_agents::memory::{backends::{config, config::{StorageConfig, Rule}, records}, HeaderChange};

#[test]
fn rules_follow_primary_before_agent_prompt() -> Result<()> {
    let phase = std::env::var("CLUAIZ_AGENT_RULES_PHASE").ok();
    if phase.is_none() {
        let root = tempfile::tempdir()?;
        for (phase, home) in [("write", "a"), ("read", "b")] {
            let reply = std::process::Command::new(std::env::current_exe()?)
                .args(["cep::methods::agents::org_rule_tests::rules_follow_primary_before_agent_prompt", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.path().join(home)).env("CLUAIZ_AGENT_RULES_PHASE", phase).env("CLUAIZ_AGENT_RULES_ROOT", root.path()).output()?;
            assert!(reply.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        }
        return Ok(());
    }
    let root = std::path::PathBuf::from(std::env::var("CLUAIZ_AGENT_RULES_ROOT")?);
    let mut settings: StorageConfig = serde_json::from_value(json!({
        "stores":{"db":{"kind":"sql","url":format!("sqlite:{}",root.join("rules.db").to_string_lossy().replace('\\',"/"))},
            "offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},
        "default":{"primary":"db"}
    }))?;
    settings.save()?;
    let header = HeaderChange { owner:Some(Some(directory::LOCAL_USER.into())), org_id:Some(Some("org_rules".into())), ..Default::default() };
    match phase.as_deref() {
        Some("write") => {
            directory::save_org(&directory::Org { id:"org_rules".into(), owner:directory::LOCAL_USER.into(), ..Default::default() })?;
            directory::set_org_rules("org_rules", "Organisation instruction\n")?;
            config::record_store("db")?.set_header("s_parent", header)?;
        }
        Some("read") => {
            assert!(!directory::org_home("org_rules").context("home")?.join(".agents/AGENTS.md").exists());
            let session_dir = cluaiz_core::EnvironmentManager::current().session_dir("s_parent");
            std::fs::create_dir_all(&session_dir)?;
            std::fs::write(session_dir.join("AGENTS.md"), "Session instruction\n")?;
            assert_eq!(rules_for("s_parent").map_err(|error| anyhow::anyhow!("{error:?}"))?, "Organisation instruction\n\nSession instruction");
            records::put("org_rules", "org_rules", "org_other", "Foreign rules must stay hidden")?;
            assert_eq!(rules_for("s_parent").map_err(|error| anyhow::anyhow!("{error:?}"))?, "Session instruction");
            directory::set_org_rules("org_rules", "Restored organisation instruction")?;
            config::named_store("files")?.set_header("s_parent", header)?;
            settings.default.primary = Some("offline".into());
            settings.sessions.insert("s_parent".into(), Rule { primary:Some("files".into()), ..Default::default() });
            settings.save()?;
            let error = rules_for("s_parent").err().context("storage error was silently lost")?;
            assert_eq!(error.kind(), Some("session_store_unavailable"));
        }
        _ => anyhow::bail!("Unknown agent rules phase"),
    }
    Ok(())
}
