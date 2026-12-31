use super::*;
use anyhow::{Context, Result};
use super::super::backends::{config, config::StorageConfig};
use cluaiz_core::prompts::Store;
use serde_json::json;

struct Checked(Store);
impl Checked {
    fn get_checked(&self, id: &str) -> Result<Option<cluaiz_core::prompts::Prompt>> { self.0.get_checked(id).map_err(anyhow::Error::msg) }
    fn list_checked(&self) -> Result<Vec<cluaiz_core::prompts::Prompt>> { self.0.list_checked().map_err(anyhow::Error::msg) }
    fn set(&self, id: &str, text: &str) -> Result<cluaiz_core::prompts::Prompt> { self.0.set(id, text).map_err(anyhow::Error::msg) }
    fn reset(&self, id: &str) -> Result<cluaiz_core::prompts::Prompt> { self.0.reset(id).map_err(anyhow::Error::msg) }
    fn history(&self, id: &str) -> Result<Vec<cluaiz_core::prompts::HistoryEntry>> { self.0.history(id).map_err(anyhow::Error::msg) }
}

#[test]
fn prompt_overrides_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_PROMPT_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-prompts-primary-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [("create", "a"), ("edit", "b"), ("reset", "a"), ("negative", "b"), ("files", "c")] {
            let reply = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::prompt_overrides::tests::prompt_overrides_across_two_homes", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join(home)).env("CLUAIZ_PROMPT_PHASE", phase).env("CLUAIZ_PROMPT_ROOT", &root).output()?;
            assert!(reply.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = std::path::PathBuf::from(std::env::var("CLUAIZ_PROMPT_ROOT")?);
    let url = |name| format!("sqlite:{}", root.join(name).to_string_lossy().replace('\\', "/"));
    let mut settings: StorageConfig = serde_json::from_value(json!({
        "stores": {"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")},
            "offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},
        "default":{"primary":"db","replicas":["replica"]}
    }))?;
    settings.save()?;
    crate::ToolsEngine::set_workspace_dir(cluaiz_core::EnvironmentManager::current().default_workspace_dir());
    let store = Checked(Store::current());
    let native = cluaiz_core::EnvironmentManager::current().global_dir.join("prompts/tools.hint.md");
    let org = directory::personal_org(directory::LOCAL_USER);
    let key = "tools.hint";
    match phase.as_deref() {
        Some("create") => {
            assert!(!store.get_checked("tools.hint")?.context("prompt")?.overridden);
            assert_eq!(store.set("tools.hint", "first")?.text, "first");
            assert_eq!(store.set("tools.hint", "second")?.text, "second");
            assert!(native.exists());
            let encoded: serde_json::Value = serde_json::from_str(&config::record_store("replica")?.record("prompt", key)?.context("replica")?)?;
            let body: OverrideRecord = serde_json::from_str(encoded["body"].as_str().context("replica body")?)?;
            assert_eq!(body.text.as_deref(), Some("second"));
            directory::save_org(&directory::Org { id:"org_other".into(), owner:directory::LOCAL_USER.into(), ..Default::default() })?;
            directory::save_user(&directory::User { id:directory::LOCAL_USER.into(), active_org:Some("org_other".into()), ..Default::default() })?;
            assert_eq!(store.get_checked("tools.hint")?.context("the same set")?.text, "second");
            assert!(store.list_checked()?.iter().any(|prompt| prompt.id == "tools.hint" && prompt.overridden));
            directory::save_user(&directory::User { id:directory::LOCAL_USER.into(), ..Default::default() })?;
            directory::remove_org("org_other")?;
            assert_eq!(store.get_checked("tools.hint")?.context("personal prompt")?.text, "second");
        }
        Some("edit") => {
            assert!(!native.exists());
            assert_eq!(store.get_checked("tools.hint")?.context("prompt")?.text, "second");
            assert_eq!(store.history("tools.hint")?[0].text, "first");
            assert!(store.list_checked()?.iter().any(|prompt| prompt.id == "tools.hint" && prompt.text == "second"));
            store.set("tools.hint", "third")?;
            assert!(native.exists());
            assert_eq!(store.history("tools.hint")?[0].text, "second");
        }
        Some("reset") => {
            assert_eq!(store.get_checked("tools.hint")?.context("prompt")?.text, "third");
            assert!(!store.reset("tools.hint")?.overridden);
            assert!(!native.exists());
            assert_eq!(store.history("tools.hint")?.iter().map(|entry| entry.text.as_str()).collect::<Vec<_>>(), ["third", "second", "first"]);
        }
        Some("negative") => {
            assert!(native.exists()); // Stale native "third" must not override the reset in the primary.
            assert!(!store.get_checked("tools.hint")?.context("prompt")?.overridden);
            records::put("prompt", key, &org, "invalid json")?;
            assert!(store.get_checked("tools.hint").is_err());
            records::put("prompt", key, &org, &serde_json::to_string(&OverrideRecord::default())?)?;
            assert!(Store::new(&root.join("unrelated")).get_checked("tools.hint").is_err());
            settings.default.primary = Some("offline".into()); settings.default.replicas.clear(); settings.save()?;
            let before = std::fs::read(&native)?;
            assert!(store.get_checked("tools.hint").is_err());
            assert!(store.list_checked().is_err());
            assert!(store.history("tools.hint").is_err());
            assert!(store.set("tools.hint", "must not replace local text").is_err());
            assert!(store.reset("tools.hint").is_err());
            assert_eq!(std::fs::read(&native)?, before);
        }
        Some("files") => {
            settings.default.primary = Some("files".into()); settings.save()?;
            store.set("tools.hint", "native primary")?;
            directory::save_org(&directory::Org { id:"org_third".into(), owner:directory::LOCAL_USER.into(), ..Default::default() })?;
            directory::save_user(&directory::User { id:directory::LOCAL_USER.into(), active_org:Some("org_third".into()), ..Default::default() })?;
            assert_eq!(store.get_checked("tools.hint")?.context("prompt")?.text, "native primary");
            assert!(config::named_store("files")?.record("prompt", key)?.is_none());
            let encoded: serde_json::Value = serde_json::from_str(&config::record_store("replica")?.record("prompt", key)?.context("replica")?)?;
            let body: OverrideRecord = serde_json::from_str(encoded["body"].as_str().context("replica body")?)?;
            assert_eq!(body.text.as_deref(), Some("native primary"));
            assert!(!store.reset("tools.hint")?.overridden);
            assert_eq!(store.history("tools.hint")?[0].text, "native primary");
        }
        _ => anyhow::bail!("Unknown prompt test phase"),
    }
    Ok(())
}
