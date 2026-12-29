use super::*;
use anyhow::{Context, Result};
use cluaiz_agents::{
    memory::{backends::{config, config::StorageConfig}, directory},
    workspace::projects::Projects,
};
use cluaiz_automation::journal::RunStore;
use serde_json::{json, Value};
use std::path::PathBuf;

#[test]
fn project_record_bridge_across_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_AUTOMATION_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!(
            "cluaiz-automation-primary-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [
            ("create", "a"),
            ("edit", "b"),
            ("verify", "a"),
            ("negative", "b"),
            ("native", "c"),
        ] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "records::tests::project_record_bridge_across_homes",
                    "--exact",
                    "--nocapture",
                ])
                .env("CLUAIZ_HOME", root.join(home))
                .env("CLUAIZ_AUTOMATION_PHASE", phase)
                .env("CLUAIZ_AUTOMATION_ROOT", &root)
                .output()?;
            assert!(
                output.status.success(),
                "{phase}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::fs::remove_dir_all(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_AUTOMATION_ROOT")?);
    let url = |name: &str| {
        format!(
            "sqlite:{}",
            root.join(name).to_string_lossy().replace('\\', "/")
        )
    };
    let mut settings: StorageConfig = serde_json::from_value(
        json!({"stores":{"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")},"auto_db":{"kind":"sql","url":url("automations.db")}},"default":{"primary":"db","replicas":["replica"]}}),
    )?;
    settings.save()?;
    let projects = Projects::shared();
    let manifest = root.join("project.json");
    let bridge = crate::runs::SessionRuns;
    if phase.as_deref() == Some("create") {
        let found = projects.create("u_owner", "Automation bridge", None)?;
        let rule = serde_json::from_value(json!({"primary":"auto_db","replicas":["replica"]}))?;
        settings.projects.insert(found.project.id.clone(), rule);
        settings.save()?;
        records::put(
            "project",
            &found.project.id,
            "org_u_owner",
            &serde_json::to_string(&found.project)?,
        )?;
        std::fs::write(manifest, json!({"id":found.project.id}).to_string())?;
        bridge.put_record(
            &found.work_dir.to_string_lossy(),
            "automation",
            "news.yaml",
            "name: news\nsteps: []\n",
        )?;
        bridge.put_record(
            &found.work_dir.to_string_lossy(),
            "automation_run",
            "news/previous.json",
            "{\"value\":1}",
        )?;
    } else if phase.as_deref() == Some("native") {
        settings.default.primary = Some("files".into());
        settings.save()?;
        let found = projects.create("u_owner", "Native automation", None)?;
        let project = found.work_dir.to_string_lossy();
        assert!(bridge.records(&project, "automation")?.is_none());
        bridge.put_record(&project, "automation", "native.json", "native body")?;
        let key = format!("{}/native.json", found.project.id);
        config::record_store("replica")?.records("automation")?;
        assert!(config::named_store("replica")?
            .record("automation", &key)?
            .is_some());
        assert!(config::named_store("files")?
            .record("automation", &key)?
            .is_none());
        bridge.delete_record(&project, "automation", "native.json")?;
        config::record_store("replica")?.records("automation")?;
        assert!(config::named_store("replica")?
            .record("automation", &key)?
            .is_none());
        return Ok(());
    } else {
        let data: Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
        let id = data["id"].as_str().context("project id")?;
        settings.projects.insert(
            id.into(),
            serde_json::from_value(json!({"primary":"auto_db","replicas":["replica"]}))?,
        );
        settings.save()?;
        let found = projects.get(id)?.context("cross-home project")?;
        let project = found.work_dir.to_string_lossy();
        match phase.as_deref() {
            Some("edit") => {
                assert_eq!(
                    bridge
                        .records(&project, "automation")?
                        .context("database")?,
                    vec![("news.yaml".into(), "name: news\nsteps: []\n".into())]
                );
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("database")?[0]
                        .1,
                    "{\"value\":1}"
                );
                bridge.put_record(
                    &project,
                    "automation_run",
                    "news/previous.json",
                    "{\"value\":2}",
                )?;
                bridge.delete_record(&project, "automation", "news.yaml")?;
            }
            Some("verify") => {
                assert!(bridge
                    .records(&project, "automation")?
                    .context("database")?
                    .is_empty());
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("database")?[0]
                        .1,
                    "{\"value\":2}"
                );
            }
            Some("negative") => {
                for name in [
                    "../escape",
                    "/absolute",
                    "news/../escape",
                    "bad\\name",
                    "news//state",
                    "bad\0name",
                ] {
                    assert!(bridge
                        .put_record(&project, "automation", name, "bad")
                        .is_err());
                }
                assert!(bridge.records(&project, "user").is_err());
                records::put(
                    "automation",
                    &format!("{id}/foreign.yaml"),
                    "org_other",
                    "hidden",
                )?;
                assert!(bridge
                    .records(&project, "automation")?
                    .context("database")?
                    .is_empty());
                records::delete("automation", &format!("{id}/foreign.yaml"))?;
                directory::save_org(&directory::Org {
                    id: "org_other".into(),
                    owner: directory::LOCAL_USER.into(),
                    ..Default::default()
                })?;
                let mut user = directory::ensure_user(directory::LOCAL_USER)?;
                user.active_org = Some("org_other".into());
                directory::save_user(&user)?;
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("another organisation is open")?[0]
                        .1,
                    "{\"value\":2}"
                );
                bridge.put_record(
                    &project,
                    "automation_run",
                    "news/other.json",
                    "made while another organisation is open",
                )?;
                user.active_org = None;
                directory::save_user(&user)?;
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("back in Personal")?
                        .iter()
                        .find(|(name, _)| name == "news/previous.json")
                        .context("previous")?
                        .1,
                    "{\"value\":2}"
                );
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("both")?
                        .len(),
                    2
                );
                bridge.delete_record(&project, "automation_run", "news/other.json")?;
                let mut down = settings.clone();
                let spec = down.stores.get_mut("auto_db").context("auto db")?;
                spec.kind = "plugin".into();
                spec.url = Some("http://127.0.0.1:1".into());
                down.save()?;
                assert!(bridge.records(&project, "automation_run").is_err());
                bridge.put_record(
                    &project,
                    "automation_run",
                    "news/previous.json",
                    "{\"value\":3}",
                )?;
                settings.save()?;
                assert_eq!(
                    bridge
                        .records(&project, "automation_run")?
                        .context("recovered")?[0]
                        .1,
                    "{\"value\":3}"
                );
            }
            _ => anyhow::bail!("Unknown test phase"),
        }
    }
    for kind in ["automation", "automation_run"] {
        config::record_store("auto_db")?.records(kind)?;
        config::record_store("replica")?.records(kind)?;
        assert_eq!(
            config::named_store("auto_db")?.records(kind)?,
            config::named_store("replica")?.records(kind)?
        );
    }
    Ok(())
}
