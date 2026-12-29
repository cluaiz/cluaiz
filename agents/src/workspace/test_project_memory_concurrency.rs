use super::concurrency_tests::isolated;
use super::*;
use crate::workspace::{memory, Workspace};
use std::sync::{Arc, Barrier};

#[test]
fn refresh_keeps_default_workspace_boundary_inside_a_repository() -> Result<()> {
    isolated("workspace::projects::memory_concurrency_tests::refresh_keeps_default_workspace_boundary_inside_a_repository", || {
        let root = PathBuf::from(std::env::var("CLUAIZ_HOME")?).join("repo");
        let home = root.join("test-home");
        let dir = home.join("workspace");
        std::fs::create_dir_all(root.join(".git"))?;
        std::fs::create_dir_all(&dir)?;
        let workspace = Workspace::scan(&dir, crate::workspace::Homes { cluaiz: Some(&home), ..Default::default() }, &[]);
        assert_eq!(workspace.root, dir);
        let saved = memory::save(&workspace, "home-fact", "Stay in this workspace.", "test", None).map_err(anyhow::Error::msg)?;
        assert_eq!(saved.path, dir.join(".agents/memory/home-fact.md"));
        assert!(!root.join(".agents/memory/home-fact.md").exists());
        let current = Workspace::scan(&dir, crate::workspace::Homes { cluaiz: Some(&home), ..Default::default() }, &[]);
        assert!(memory::live(&current, "home-fact").is_some());
        memory::forget(&current, "home-fact").map_err(anyhow::Error::msg)?;
        assert!(!saved.path.exists());
        Ok(())
    })
}

#[test]
fn linked_private_facts_survive_refresh() -> Result<()> {
    isolated(
        "workspace::projects::memory_concurrency_tests::linked_private_facts_survive_refresh",
        || {
            let projects = Projects::shared();
            let external = PathBuf::from(std::env::var("CLUAIZ_HOME")?).join("external");
            std::fs::create_dir_all(&external)?;
            let (linked, _) = projects.link("u_owner", &external, None, None)?;
            let home = linked.folder.clone();
            let dir = home.join(".agents/memory");
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("private-fact.md");
            std::fs::write(&path, "---\nname: private-fact\ncreated: 2026-01-01T00:00:00Z\n---\nOriginal private fact.\n")?;
            if std::env::var("CLUAIZ_PROJECT_PRIMARY")? == "db" {
                records::put_native_with_hint(
                    "project_memory",
                    &format!("{}/private-fact", linked.project.id),
                    &directory::personal_org(directory::LOCAL_USER),
                    &std::fs::read_to_string(&path)?,
                    serde_json::json!({"project_home":true}),
                )?;
            }
            let workspace = Workspace::scan(
                &external,
                crate::workspace::Homes {
                    project: Some(&home),
                    ..Default::default()
                },
                &[],
            );
            assert!(memory::live(&workspace, "private-fact").is_some());
            assert!(memory::save(
                &workspace,
                "private-fact",
                "Must not overwrite.",
                "test",
                None
            )
            .err()
            .context("duplicate")?
            .contains("already exists"));
            memory::save(
                &workspace,
                "private-fact",
                "Updated private fact.",
                "test",
                Some("private-fact"),
            )
            .map_err(anyhow::Error::msg)?;
            let private_updated = std::fs::read_to_string(&path)?.contains("Updated private fact.");
            let public_created = external.join(".agents/memory/private-fact.md").exists();
            println!("private fact edit: private_updated={private_updated}, public_created={public_created}");
            assert!(private_updated, "editing a private fact must update its private file");
            assert!(!public_created, "editing a private fact must not create a public repository file");
            let current = Workspace::scan(
                &external,
                crate::workspace::Homes {
                    project: Some(&home),
                    ..Default::default()
                },
                &[],
            );
            assert_eq!(
                memory::live(&current, "private-fact")
                    .context("updated")?
                    .body()
                    .map_err(anyhow::Error::msg)?,
                "Updated private fact."
            );
            memory::forget(&current, "private-fact").map_err(anyhow::Error::msg)?;
            assert!(Workspace::scan(
                &external,
                crate::workspace::Homes {
                    project: Some(&home),
                    ..Default::default()
                },
                &[]
            )
            .memory
            .is_empty());
            Ok(())
        },
    )
}

#[test]
fn concurrent_fact_creates_reject_duplicate_name() -> Result<()> {
    isolated("workspace::projects::memory_concurrency_tests::concurrent_fact_creates_reject_duplicate_name", || {
        let found = Projects::shared().create("u_owner", "Facts", None)?;
        let barrier = Arc::new(Barrier::new(2));
        let outcomes = std::thread::scope(
            |scope| -> Result<Vec<(String, Result<memory::Saved, String>)>> {
                let handles: Vec<_> = ["First fact.", "Second fact."]
                    .into_iter()
                    .map(|body| {
                        let barrier = barrier.clone();
                        let workspace = Workspace::for_folder(&found.work_dir, &[]);
                        scope.spawn(move || {
                            barrier.wait();
                            (
                                body.to_owned(),
                                memory::save(&workspace, "same-name", body, "test", None),
                            )
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle
                            .join()
                            .map_err(|_| anyhow::anyhow!("Fact writer panicked"))
                    })
                    .collect()
            },
        )?;
        assert_eq!(
            outcomes.iter().filter(|(_, value)| value.is_ok()).count(),
            1
        );
        assert!(outcomes
            .iter()
            .find_map(|(_, value)| value.as_ref().err())
            .context("duplicate error")?
            .contains("already exists"));
        let winner = outcomes
            .iter()
            .find(|(_, value)| value.is_ok())
            .context("winner")?;
        let workspace = Workspace::for_folder(&found.work_dir, &[]);
        assert_eq!(workspace.memory.len(), 1);
        assert_eq!(
            memory::live(&workspace, "same-name")
                .context("fact")?
                .body()
                .map_err(anyhow::Error::msg)?,
            winner.0
        );
        assert_eq!(
            super::super::split_front_matter(&std::fs::read_to_string(
                memory::folder(&workspace).join("same-name.md")
            )?)
            .1,
            winner.0
        );
        Ok(())
    })
}

#[test]
fn rename_and_reads_keep_one_folder_and_rebase_memory_writes() -> Result<()> {
    isolated(
        "workspace::projects::memory_concurrency_tests::rename_and_reads_keep_one_folder_and_rebase_memory_writes",
        || {
            let projects = Projects::shared();
            let found = projects.create("u_owner", "Initial", None)?;
            std::fs::write(found.work_dir.join("keep.txt"), "user data")?;
            let workspace = Workspace::for_folder(&found.work_dir, &[]);
            let barrier = Arc::new(Barrier::new(3));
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
                let read = {
                    let barrier = barrier.clone();
                    let id = &found.project.id;
                    scope.spawn(move || -> Result<()> {
                        barrier.wait();
                        for _ in 0..64 {
                            Projects::shared().get(id)?.context("read")?;
                            assert!(Projects::shared().dirs(id)?.is_some());
                        }
                        Ok(())
                    })
                };
                let facts = scope.spawn(move || -> Result<()> {
                    barrier.wait();
                    for n in 0..16 {
                        memory::save(
                            &workspace,
                            &format!("fact-{n}"),
                            "Keep through rename.",
                            "test",
                            None,
                        )
                        .map_err(anyhow::Error::msg)?;
                    }
                    Ok(())
                });
                rename
                    .join()
                    .map_err(|_| anyhow::anyhow!("Rename panicked"))??;
                read.join()
                    .map_err(|_| anyhow::anyhow!("Read panicked"))??;
                facts
                    .join()
                    .map_err(|_| anyhow::anyhow!("Memory writer panicked"))??;
                Ok(())
            })?;
            let current = projects
                .get(&found.project.id)?
                .context("current project")?;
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
            let workspace = Workspace::for_folder(&current.work_dir, &[]);
            assert_eq!(workspace.memory.len(), 16);
            for n in 0..16 {
                assert!(memory::folder(&workspace)
                    .join(format!("fact-{n}.md"))
                    .is_file());
            }
            Ok(())
        },
    )
}
