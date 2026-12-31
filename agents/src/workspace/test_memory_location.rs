use super::*;
use anyhow::{Context, Result};
use crate::memory::{backends::{config, config::StorageConfig}, directory};
use serde_json::{json, Value};

#[test]
fn private_facts_keep_their_location_across_homes_and_copies() -> Result<()> {
    let phase = std::env::var("CLUAIZ_FACT_LOCATION_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-fact-location-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("repo"))?;
        for (phase, home) in [("create", "a"), ("edit", "b"), ("negative", "b"), ("forget", "b")] {
            let result = std::process::Command::new(std::env::current_exe()?)
                .args(["workspace::memory::location_tests::private_facts_keep_their_location_across_homes_and_copies", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join(home)).env("CLUAIZ_FACT_LOCATION_PHASE", phase)
                .env("CLUAIZ_FACT_LOCATION_ROOT", &root).output()?;
            assert!(result.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            println!("private fact location: {phase} passed");
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_FACT_LOCATION_ROOT")?);
    let url = |name: &str| format!("sqlite:{}", root.join(name).to_string_lossy().replace('\\', "/"));
    let settings: StorageConfig = serde_json::from_value(json!({
        "stores":{"db":{"kind":"sql","url":url("db.sqlite")},"replica":{"kind":"sql","url":url("replica.sqlite")}},
        "default":{"primary":if phase.as_deref()==Some("create") { "files" } else { "db" },"replicas":["replica"]}
    }))?;
    settings.save()?;
    let projects = super::super::projects::Projects::shared();
    let repo = root.join("repo");
    let public = repo.join(".agents/memory/confidential.md");
    if phase.as_deref() == Some("create") {
        let (found, _) = projects.link("u_owner", &repo, None, None)?;
        let private = found.folder.join(".agents/memory/confidential.md");
        std::fs::create_dir_all(private.parent().context("private folder")?)?;
        std::fs::write(&private, "---\nname: confidential\ncreated: 2026-12-10T00:00:00Z\n---\nInitial private fact.\n")?;
        let workspace = Workspace::scan(&repo, super::super::Homes { project: Some(&found.folder), ..Default::default() }, &[]);
        save(&workspace, "confidential", "Private from home A.", "test", Some("confidential")).map_err(anyhow::Error::msg)?;
        let replica = config::record_store("replica")?;
        let db = config::named_store("db")?;
        records::copy_kind(replica.as_ref(), db.as_ref(), "project")?;
        records::copy_kind(replica.as_ref(), db.as_ref(), "project_memory")?;
        let key = format!("{}/confidential", found.project.id);
        let record: Value = serde_json::from_str(&db.record("project_memory", &key)?.context("copied fact")?)?;
        assert_eq!(record["native"]["project_home"], true);
        assert_eq!(record["body"].as_str(), Some(std::fs::read_to_string(&private)?.as_str()));
        std::fs::write(root.join("id.txt"), &found.project.id)?;
        std::fs::create_dir_all(public.parent().context("public folder")?)?;
        std::fs::write(&public, "---\nname: confidential\n---\nPublic file must stay.\n")?;
    } else {
        let id = std::fs::read_to_string(root.join("id.txt"))?;
        let found = projects.get(&id)?.context("project in new home")?;
        let private = found.folder.join(".agents/memory/confidential.md");
        let key = format!("{id}/confidential");
        let scan = || Workspace::for_folder(&repo, &[]);
        let public_before = std::fs::read(&public)?;
        if phase.as_deref() == Some("edit") {
            assert!(!private.exists(), "home B starts without the private file");
            let workspace = scan();
            let item = live(&workspace, "confidential").context("private database fact")?;
            assert_eq!(item.path, private);
            assert_eq!(item.body().map_err(anyhow::Error::msg)?, "Private from home A.");
            let saved = save(&workspace, "confidential", "Private from home B.", "test", Some("confidential")).map_err(anyhow::Error::msg)?;
            assert_eq!(saved.path, private);
            assert!(std::fs::read_to_string(&private)?.contains("Private from home B."));
        } else if phase.as_deref() == Some("negative") {
            let db = config::named_store("db")?;
            let encoded = db.record("project_memory", &key)?.context("valid fact")?;
            let original: Value = serde_json::from_str(&encoded)?;
            let private_before = std::fs::read(&private)?;
            for hint in [None, Some(json!(null)), Some(json!({})), Some(json!({"project_home":"true"})), Some(json!({"project_home":0}))] {
                let mut bad = original.clone();
                bad.as_object_mut().context("envelope")?.remove("native");
                if let Some(hint) = hint { bad["native"] = hint; }
                db.put_record("project_memory", &key, &directory::personal_org(directory::LOCAL_USER), &bad.to_string())?;
                let workspace = scan();
                assert!(workspace.memory_error.as_deref().is_some_and(|error| error.contains("project_home boolean")));
                assert!(save(&workspace, "confidential", "Must not write.", "test", Some("confidential")).is_err());
                assert!(forget(&workspace, "confidential").is_err());
                assert_eq!(std::fs::read(&private)?, private_before);
                assert_eq!(std::fs::read(&public)?, public_before);
            }
            db.put_record("project_memory", &key, &directory::personal_org(directory::LOCAL_USER), &encoded)?;
            records::put_native_with_hint("project_memory", &format!("{id}/foreign"), "other_org", "invalid", json!({"project_home":"invalid"}))?;
            assert!(scan().memory_error.is_none(), "foreign hints are filtered first");
            records::put_native_with_hint("project_memory", "orphan/secret", &directory::personal_org(directory::LOCAL_USER), "---\nname: secret\n---\nPrivate.\n", json!({"project_home":true}))?;
            let orphan_root = root.join("never-created");
            let orphan = Workspace { root: orphan_root.clone(), memory_project: Some("orphan".into()), ..Default::default() };
            assert!(matches!(primary(&orphan), Err(error) if error.contains("no local project home")));
            assert!(!orphan_root.exists(), "unknown private homes do not create directories");
            assert!(!repo.join(".agents/memory/secret.md").exists());
        } else if phase.as_deref() == Some("forget") {
            forget(&scan(), "confidential").map_err(anyhow::Error::msg)?;
            assert!(!private.exists());
            assert!(scan().memory.is_empty());
        } else { anyhow::bail!("Unknown private fact phase"); }
        assert_eq!(std::fs::read(&public)?, public_before, "private operations never change the public same-name file");
    }
    config::record_store("replica")?.records("project_memory")?;
    if phase.as_deref() != Some("create") {
        assert_eq!(config::named_store("db")?.records("project_memory")?, config::named_store("replica")?.records("project_memory")?);
    }
    Ok(())
}
