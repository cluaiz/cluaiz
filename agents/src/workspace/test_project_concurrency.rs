use super::*;
use crate::memory::backends::config::StorageConfig;
use serde_json::json;
use std::sync::{Arc, Barrier};

pub(super) fn isolated(name: &str, test: impl FnOnce() -> Result<()>) -> Result<()> {
    if std::env::var("CLUAIZ_PROJECT_CONCURRENCY").as_deref() == Ok(name) {
        let home = PathBuf::from(std::env::var("CLUAIZ_HOME")?);
        let url = |file: &str| {
            format!(
                "sqlite:{}",
                home.join(file).to_string_lossy().replace('\\', "/")
            )
        };
        let mode = std::env::var("CLUAIZ_PROJECT_PRIMARY")?;
        let config: StorageConfig = serde_json::from_value(json!({
            "stores":{"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")}},
            "default":{"primary":mode,"replicas":["replica"]}
        }))?;
        config.save()?;
        test()?;
        crate::memory::backends::config::record_store("replica")?.records("project_memory")?;
        return Ok(());
    }
    let root = std::env::temp_dir().join(format!(
        "cluaiz-project-concurrency-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&root)?;
    for mode in ["files", "db"] {
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([name.to_owned(), "--exact".into(), "--nocapture".into()])
            .env("CLUAIZ_HOME", root.join(mode))
            .env("CLUAIZ_PROJECT_CONCURRENCY", name)
            .env("CLUAIZ_PROJECT_PRIMARY", mode)
            .output()?;
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    crate::memory::test_home::remove_folder(root)?;
    Ok(())
}

#[test]
fn concurrent_project_edits_reject_one_stale_revision() -> Result<()> {
    isolated("workspace::projects::concurrency_tests::concurrent_project_edits_reject_one_stale_revision", || {
        let projects = Projects::shared();
        let found = projects.create("u_owner", "Before", None)?;
        let barrier = Arc::new(Barrier::new(2));
        let outcomes = std::thread::scope(|scope| -> Result<Vec<Result<Found>>> {
            let handles: Vec<_> = ["First", "Second"]
                .into_iter()
                .map(|name| {
                    let barrier = barrier.clone();
                    let id = &found.project.id;
                    scope.spawn(move || {
                        barrier.wait();
                        Projects::shared().update(id, 1, Some(name), None)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .map_err(|_| anyhow::anyhow!("Writer panicked"))
                })
                .collect()
        })?;
        assert_eq!(outcomes.iter().filter(|value| value.is_ok()).count(), 1);
        let failure = outcomes
            .iter()
            .find_map(|value| value.as_ref().err())
            .context("stale error")?;
        assert!(failure.to_string().contains("stale"));
        let winner = outcomes
            .iter()
            .find_map(|value| value.as_ref().ok())
            .context("winner")?;
        let saved = projects.get(&found.project.id)?.context("saved")?;
        assert_eq!(saved.project.revision, 2);
        assert_eq!(saved.project.name, winner.project.name);
        Ok(())
    })
}

#[test]
fn reads_racing_with_rename_keep_one_local_folder() -> Result<()> {
    isolated(
        "workspace::projects::concurrency_tests::reads_racing_with_rename_keep_one_local_folder",
        || {
            let projects = Projects::shared();
            let found = projects.create("u_owner", "Initial", None)?;
            std::fs::write(found.work_dir.join("keep.txt"), "user data")?;
            let barrier = Arc::new(Barrier::new(2));
            std::thread::scope(|scope| -> Result<()> {
                let rename = {
                    let barrier = barrier.clone();
                    let id = &found.project.id;
                    scope.spawn(move || -> Result<()> {
                        barrier.wait();
                        for n in 0..32 {
                            let current = Projects::shared().get(id)?.context("rename lookup")?;
                            Projects::shared().update(
                                id,
                                current.project.revision,
                                Some(&format!("Renamed {n}")),
                                None,
                            )?;
                        }
                        Ok(())
                    })
                };
                let read = scope.spawn(|| -> Result<()> {
                    barrier.wait();
                    for _ in 0..64 {
                        projects.get(&found.project.id)?.context("read")?;
                        assert!(projects.dirs(&found.project.id)?.is_some());
                    }
                    Ok(())
                });
                rename
                    .join()
                    .map_err(|_| anyhow::anyhow!("Rename panicked"))??;
                read.join()
                    .map_err(|_| anyhow::anyhow!("Reader panicked"))??;
                Ok(())
            })?;
            let current = projects.get(&found.project.id)?.context("current")?;
            assert_eq!(
                std::fs::read_to_string(current.work_dir.join("keep.txt"))?,
                "user data"
            );
            assert_eq!(
                projects
                    .local()
                    .iter()
                    .filter(|local| local.project.id == found.project.id)
                    .count(),
                1
            );
            assert_eq!(
                std::fs::read_dir(&projects.root)?
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.path().is_dir())
                    .count(),
                1
            );
            Ok(())
        },
    )
}
