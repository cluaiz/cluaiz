use super::*;
use crate::memory::backends::{config, config::StorageConfig};
use anyhow::{Context, Result};
use serde_json::{json, Value};

#[test]
fn project_facts_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_FACT_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!(
            "cluaiz-facts-primary-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [
            ("create", "a"),
            ("edit", "b"),
            ("delete", "a"),
            ("negative", "b"),
            ("native", "c"),
        ] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "workspace::memory::primary_tests::project_facts_across_two_homes",
                    "--exact",
                    "--nocapture",
                ])
                .env("CLUAIZ_HOME", root.join(home))
                .env("CLUAIZ_FACT_PHASE", phase)
                .env("CLUAIZ_FACT_ROOT", &root)
                .output()?;
            assert!(
                output.status.success(),
                "{phase}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_FACT_ROOT")?);
    let url = |name: &str| {
        format!(
            "sqlite:{}",
            root.join(name).to_string_lossy().replace('\\', "/")
        )
    };
    let settings: StorageConfig = serde_json::from_value(
        json!({"stores":{"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")}},"default":{"primary":"db","replicas":["replica"]}}),
    )?;
    settings.save()?;
    let projects = super::super::projects::Projects::shared();
    let manifest = root.join("manifest.json");
    if phase.as_deref() == Some("native") {
        let mut native = settings.clone();
        native.default.primary = Some("files".into());
        native.save()?;
        let project = projects.create("u_owner", "Native files", None)?;
        let workspace = Workspace::for_folder(&project.work_dir, &[]);
        let saved = save(&workspace, "native-fact", "Keep both copies.", "test", None)
            .map_err(anyhow::Error::msg)?;
        let key = format!("{}/native-fact", project.project.id);
        assert!(saved.path.is_file());
        config::record_store("replica")?.records("project_memory")?;
        assert!(config::named_store("replica")?
            .record("project_memory", &key)?
            .is_some());
        assert!(config::named_store("files")?
            .record("project_memory", &key)?
            .is_none());
        forget(
            &Workspace::for_folder(&project.work_dir, &[]),
            "native-fact",
        )
        .map_err(anyhow::Error::msg)?;
        config::record_store("replica")?.records("project_memory")?;
        assert!(!saved.path.exists());
        assert!(config::named_store("replica")?
            .record("project_memory", &key)?
            .is_none());
        return Ok(());
    } else if phase.as_deref() == Some("create") {
        let project = projects.create("u_owner", "Memory test", None)?;
        let workspace = Workspace::for_folder(&project.work_dir, &[]);
        let saved = save(&workspace, "deploy-port", "Port is 9000.", "test", None)
            .map_err(anyhow::Error::msg)?;
        let text = std::fs::read_to_string(&saved.path)?;
        assert_eq!(
            records::get(
                "project_memory",
                &format!("{}/deploy-port", project.project.id)
            )?
            .as_deref(),
            Some(text.as_str())
        );
        std::fs::write(&manifest, json!({"id":project.project.id,"folder":project.folder,"created":split_front_matter(&text).0["created"]}).to_string())?;
        let repo = root.join("linked-repo");
        let sub = repo.join("sub");
        std::fs::create_dir_all(repo.join(".git"))?;
        std::fs::create_dir_all(&sub)?;
        let (linked, _) = projects.link("u_owner", &sub, None, None)?;
        let outside = Workspace::for_folder(&sub, &[]);
        assert_eq!(outside.root, repo);
        save(
            &outside,
            "linked-fact",
            "Visible inside and outside chat.",
            "test",
            None,
        )
        .map_err(anyhow::Error::msg)?;
        assert!(records::get(
            "project_memory",
            &format!("{}/linked-fact", linked.project.id)
        )?
        .is_some());
        let dirs = projects.dirs(&linked.project.id)?.context("linked dirs")?;
        tokio::runtime::Runtime::new()?.block_on(crate::ToolsEngine::in_project(
            Some(std::sync::Arc::new(dirs)),
            async {
                let inside = Workspace::for_folder(&sub, &[]);
                assert_eq!(
                    inside.memory_project.as_deref(),
                    Some(linked.project.id.as_str())
                );
                assert!(live(&inside, "linked-fact").is_some());
            },
        ));
    } else {
        let data: Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
        let id = data["id"].as_str().context("id")?;
        let project = projects.get(id)?.context("project")?;
        let scan = || Workspace::for_folder(&project.work_dir, &[]);
        match phase.as_deref() {
            Some("edit") => {
                assert!(!folder(&scan()).exists());
                let workspace = scan();
                assert_eq!(
                    live(&workspace, "deploy-port")
                        .context("DB fact")?
                        .body()
                        .map_err(anyhow::Error::msg)?,
                    "Port is 9000."
                );
                let saved = save(
                    &workspace,
                    "deploy-port",
                    "Port is 9100.",
                    "test",
                    Some("deploy-port"),
                )
                .map_err(anyhow::Error::msg)?;
                assert!(saved.path.is_file());
                let text = std::fs::read_to_string(saved.path)?;
                assert_eq!(
                    split_front_matter(&text).0["created"].as_str(),
                    data["created"].as_str()
                );
                let second = save(
                    &workspace,
                    "deploy-port-2",
                    "A different subject.",
                    "test",
                    None,
                )
                .map_err(anyhow::Error::msg)?;
                assert_eq!(second.name, "deploy-port-2");
                assert!(scan()
                    .read_item("deploy-port", Some("memory"))
                    .map_err(anyhow::Error::msg)?
                    .1
                    .contains("9100"));
                let name = "a".repeat(MAX_NAME_CHARS);
                save(&scan(), &name, "First long name.", "test", None)
                    .map_err(anyhow::Error::msg)?;
                assert!(save(&scan(), &name, "Must not overwrite.", "test", None)
                    .err()
                    .context("duplicate error")?
                    .contains("already exists"));
                let second_name = format!("{}-2", "a".repeat(MAX_NAME_CHARS - 2));
                let second = save(&scan(), &second_name, "Second long name.", "test", None)
                    .map_err(anyhow::Error::msg)?;
                assert_eq!(second.name.len(), MAX_NAME_CHARS);
                assert!(second.name.ends_with("-2"));
                assert!(scan().memory_error.is_none());
            }
            Some("delete") => {
                assert!(
                    std::fs::read_to_string(folder(&scan()).join("deploy-port.md"))?
                        .contains("9000")
                );
                let workspace = scan();
                assert!(live(&workspace, "deploy-port")
                    .context("updated DB fact")?
                    .body()
                    .map_err(anyhow::Error::msg)?
                    .contains("9100"));
                forget(&workspace, "deploy-port").map_err(anyhow::Error::msg)?;
                assert!(!folder(&workspace).join("deploy-port.md").exists());
                assert!(scan().find("deploy-port", Some(Kind::Memory)).is_none());
            }
            Some("negative") => {
                let workspace = scan();
                assert!(folder(&workspace).join("deploy-port.md").exists());
                assert!(workspace.find("deploy-port", Some(Kind::Memory)).is_none());
                let key = format!("{id}/bad");
                records::put("project_memory", &key, "org_u_owner", "bad markdown")?;
                assert!(scan().memory_error.is_some());
                records::delete("project_memory", &key)?;
                records::put("project_memory", &key, "other_org", "bad markdown")?;
                assert!(scan().memory_error.is_none());
                records::delete("project_memory", &key)?;
                let key = format!("{id}/../escape");
                records::put(
                    "project_memory",
                    &key,
                    "org_u_owner",
                    "---\nname: escape\n---\nwrong",
                )?;
                assert!(scan().memory_error.is_some());
                records::delete("project_memory", &key)?;
                let mut down = settings.clone();
                down.stores.get_mut("db").context("db")?.kind = "plugin".into();
                down.stores.get_mut("db").context("db")?.url = Some("http://127.0.0.1:1".into());
                down.save()?;
                let unavailable = scan();
                assert!(unavailable.memory.is_empty() && unavailable.memory_error.is_some());
                assert!(unavailable
                    .read_item("deploy-port-2", Some("memory"))
                    .is_err());
                assert!(save(&unavailable, "new", "Fact.", "test", None).is_err());
                assert!(forget(&unavailable, "deploy-port-2").is_err());
                settings.save()?;
                assert!(scan().memory_error.is_none());
            }
            _ => anyhow::bail!("Unknown test phase"),
        }
    }
    config::record_store("db")?.records("project_memory")?;
    config::record_store("replica")?.records("project_memory")?;
    assert_eq!(
        config::named_store("db")?.records("project_memory")?,
        config::named_store("replica")?.records("project_memory")?
    );
    Ok(())
}
