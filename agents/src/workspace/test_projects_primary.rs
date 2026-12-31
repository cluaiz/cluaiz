use super::*;
use crate::memory::backends::{config, config::StorageConfig, records};
use serde_json::json;

#[test]
fn test_projects_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_PROJECT_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!(
            "cluaiz-project-primary-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [
            ("create", "a"),
            ("edit", "b"),
            ("remove", "a"),
            ("negative", "b"),
        ] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "workspace::projects::primary_tests::test_projects_across_two_homes",
                    "--exact",
                    "--nocapture",
                ])
                .env("CLUAIZ_HOME", root.join(home))
                .env("CLUAIZ_PROJECT_PHASE", phase)
                .env("CLUAIZ_PROJECT_DB_ROOT", &root)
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
    let root = PathBuf::from(std::env::var("CLUAIZ_PROJECT_DB_ROOT")?);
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
    let projects = Projects::shared();
    let manifest = root.join("ids.json");
    if phase.as_deref() == Some("create") {
        let first = projects.create("u_owner", "Office", Some(json!({"icon":"test"})))?;
        let second = projects.create("u_owner", "Office", None)?;
        assert_ne!(first.folder, second.folder);
        let outside = root.join("linked");
        std::fs::create_dir_all(&outside)?;
        std::fs::write(outside.join("keep.txt"), "keep")?;
        let (linked, created) = projects.link("u_owner", &outside, None, None)?;
        assert!(created);
        std::fs::write(first.folder.join("user.txt"), "keep user data")?;
        std::fs::write(&manifest,json!({"first":first.project.id,"second":second.project.id,"linked":linked.project.id,"first_folder":first.folder}).to_string())?;
        assert_eq!(
            serde_json::from_slice::<Project>(&std::fs::read(
                first.folder.join(".agents").join(FILE)
            )?)?,
            first.project
        );
    } else {
        let ids: Value = serde_json::from_slice(&std::fs::read(&manifest)?)?;
        let id = ids["first"].as_str().context("first id")?;
        match phase.as_deref() {
            Some("edit") => {
                let collision = projects.root.join(id);
                std::fs::create_dir_all(collision.join(".agents"))?;
                let other = projects
                    .get(ids["second"].as_str().context("second")?)?
                    .context("second project")?;
                std::fs::write(
                    collision.join(".agents").join(FILE),
                    serde_json::to_string(&other.project)?,
                )?;
                std::fs::write(collision.join("keep.txt"), "unrelated folder")?;
                let readers = std::thread::scope(|scope| -> Result<Vec<Found>> {
                    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
                    let handles: Vec<_> = (0..8)
                        .map(|_| {
                            let barrier = barrier.clone();
                            let root = projects.root.clone();
                            scope.spawn(move || -> Result<Found> {
                                barrier.wait();
                                Projects::new(root).get(id)?.context("parallel first read")
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|handle| {
                            handle
                                .join()
                                .map_err(|_| anyhow::anyhow!("Reader panicked"))?
                        })
                        .collect()
                })?;
                assert!(readers
                    .iter()
                    .all(|found| found.folder == readers[0].folder));
                let first = projects.get(id)?.context("cross-home project")?;
                assert!(first.folder.join(".agents").join(FILE).is_file());
                assert_ne!(first.folder, collision);
                std::fs::write(first.work_dir.join("new-home.txt"), "same folder")?;
                assert_eq!(
                    projects.dirs(id)?.context("first dirs")?.work,
                    first.work_dir
                );
                assert_eq!(
                    projects.dirs(id)?.context("second dirs")?.work,
                    first.work_dir
                );
                assert_eq!(projects.list()?.len(), 3);
                assert!(projects.dirs(id)?.is_some());
                assert_eq!(
                    projects
                        .get(ids["linked"].as_str().context("linked id")?)?
                        .context("linked")?
                        .work_dir,
                    root.join("linked")
                );
                let changed = projects.update(
                    id,
                    1,
                    Some("Yearly"),
                    Some(Some(json!({"icon":"changed"}))),
                )?;
                assert_eq!(changed.project.revision, 2);
                assert_eq!(changed.project.name, "Yearly");
                assert!(projects.update(id, 1, Some("stale"), None).is_err());
                assert!(projects.touch(id)?.project.opened.is_some());
                assert!(changed.folder.join(".agents").join(FILE).exists());
                assert_eq!(
                    std::fs::read_to_string(collision.join("keep.txt"))?,
                    "unrelated folder"
                );
                assert_eq!(
                    serde_json::from_slice::<Project>(&std::fs::read(
                        collision.join(".agents").join(FILE)
                    )?)?
                    .id,
                    other.project.id
                );
                assert_eq!(
                    std::fs::read_to_string(
                        projects
                            .get(id)?
                            .context("stable folder")?
                            .work_dir
                            .join("new-home.txt")
                    )?,
                    "same folder"
                );
            }
            Some("remove") => {
                let first = projects.get(id)?.context("updated project")?;
                assert_eq!(first.project.name, "Yearly");
                assert_eq!(
                    std::fs::read_to_string(first.work_dir.join("user.txt"))?,
                    "keep user data"
                );
                let local: Project = serde_json::from_slice(&std::fs::read(
                    first.folder.join(".agents").join(FILE),
                )?)?;
                assert_eq!(local.name, "Office");
                assert!(projects.update(id, 1, Some("stale"), None).is_err());
                projects.touch(id)?;
                projects.remove(id)?;
                assert!(first.folder.join(".agents").join(REMOVED).exists());
                assert!(first.work_dir.join("user.txt").exists());
                assert!(projects.get(id)?.is_none());
            }
            Some("negative") => {
                assert!(projects.get(id)?.is_none());
                assert!(projects.list()?.iter().all(|f| f.project.id != id));
                assert!(root.join("linked/keep.txt").exists());
                records::put("project", "bad", "org_u_owner", "invalid JSON")?;
                let others = projects.list()?;
                assert!(projects.get("bad").is_err() && !others.is_empty() && others.iter().all(|f| f.project.id != "bad"));
                assert_eq!(records::get("project", "bad")?.as_deref(), Some("invalid JSON"), "it stays as it is");
                records::delete("project", "bad")?;
                let mut bad = projects
                    .get(ids["second"].as_str().context("second")?)?
                    .context("second project")?
                    .project;
                bad.id = "../escape".into();
                records::put(
                    "project",
                    &bad.id,
                    "org_u_owner",
                    &serde_json::to_string(&bad)?,
                )?;
                assert!(projects.get(&bad.id).is_err());
                records::delete("project", &bad.id)?;
                let mut down = settings.clone();
                down.stores.get_mut("db").context("db")?.kind = "plugin".into();
                down.stores.get_mut("db").context("db")?.url = Some("http://127.0.0.1:1".into());
                down.save()?;
                assert!(
                    projects
                        .get(ids["second"].as_str().context("second")?)
                        .is_err()
                        && projects.list().is_err()
                );
                let queued = projects.create("u_owner", "Queued while unavailable", None)?;
                assert!(queued.folder.join(".agents").join(FILE).exists());
                settings.save()?;
                assert!(projects.get(&queued.project.id)?.is_some());
            }
            _ => anyhow::bail!("Unknown test phase"),
        }
    }
    config::record_store("db")?.records("project")?;
    config::record_store("replica")?.records("project")?;
    assert_eq!(
        config::named_store("db")?.records("project")?,
        config::named_store("replica")?.records("project")?
    );
    Ok(())
}
