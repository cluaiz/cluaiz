use super::*;
use anyhow::{Context, Result};
use cluaiz_agents::{
    memory::backends::{config, config::StorageConfig},
    workspace::projects::Projects,
};
use cluaiz_automation::run::state;
use cluaiz_automation::{format::Format, journal::Paths, store::Store};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};

fn write_steps(record: &cluaiz_automation::journal::RunRecord) -> Result<()> {
    use cluaiz_automation::journal::RunStore;
    let runs = crate::runs::SessionRuns;
    let key = record.key();
    let start = json!({"id":"s1","kind":"set","place":"steps[0]","item":null});
    let finish = json!({
        "id":"s1","kind":"set","place":"steps[0]","item":null,"status":"succeeded",
        "attempts":[],"input":{},"output":{"id":"nested","kind":"value"},
        "error":null,"tokens":null,"model":null,"detail":null
    });
    runs.append(&key, "step_started", start)?;
    runs.append(&key, "step_finished", finish)?;
    runs.append(&key, "step_started", json!({"id":"wait_step","kind":"wait","place":"steps[1]","item":null}))?;
    Ok(())
}

fn check_step_replay(record: &cluaiz_automation::journal::RunRecord) -> Result<()> {
    use cluaiz_automation::journal::{journal_of, RunStore};
    let replay = journal_of(&crate::runs::SessionRuns.events(&record.key())?);
    assert_eq!(replay.started.get("s1"), Some(&0));
    assert_eq!(replay.started.get("wait_step"), Some(&1));
    assert_eq!(replay.finished.len(), 1);
    assert_eq!(replay.finished[0].id, "s1");
    assert_eq!(replay.finished[0].kind, "set");
    assert_eq!(replay.finished[0].output, json!({"id":"nested","kind":"value"}));
    assert_eq!(replay.unfinished.len(), 1);
    assert_eq!(replay.unfinished[0].id, "wait_step");
    Ok(())
}

#[test]
fn automation_files_and_settings_across_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_AUTOMATION_STORE_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!(
            "cluaiz-automation-store-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root)?;
        // The folder for temporary files is a link on macOS; the Engine keeps its folders by their real path
        #[cfg(unix)]
        let root = root.canonicalize()?;
        for (phase, home) in [
            ("create", "a"),
            ("edit", "b"),
            ("remove", "a"),
            ("negative", "b"),
            ("native", "c"),
        ] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "records::store_tests::automation_files_and_settings_across_homes",
                    "--exact",
                    "--nocapture",
                ])
                .env("CLUAIZ_HOME", root.join(home))
                .env("CLUAIZ_AUTOMATION_STORE_PHASE", phase)
                .env("CLUAIZ_AUTOMATION_STORE_ROOT", &root)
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
    let root = PathBuf::from(std::env::var("CLUAIZ_AUTOMATION_STORE_ROOT")?);
    let url = |file: &str| {
        format!(
            "sqlite:{}",
            root.join(if phase.as_deref() == Some("native") { format!("native-{file}") } else { file.to_owned() }).to_string_lossy().replace('\\', "/")
        )
    };
    let mut settings: StorageConfig = serde_json::from_value(
        json!({"stores":{"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")}},"default":{"primary":"db","replicas":["replica"]}}),
    )?;
    if phase.as_deref() == Some("native") {
        settings.default.primary = Some("files".into());
    }
    settings.save()?;
    let projects = Projects::shared();
    let manifest = root.join("project.json");
    let found = if matches!(phase.as_deref(), Some("create" | "native")) {
        let found = projects.create("u_owner", "Stored automation", None)?;
        if phase.as_deref() == Some("create") {
            std::fs::write(&manifest, json!({"id":found.project.id}).to_string())?;
        }
        found
    } else {
        let data: Value = serde_json::from_slice(&std::fs::read(manifest)?)?;
        projects
            .get(data["id"].as_str().context("project id")?)?
            .context("project")?
    };
    if phase.as_deref() != Some("native") {
        settings.projects.insert(found.project.id.clone(), serde_json::from_value(json!({"primary":"replica","replicas":["db"]}))?);
        settings.save()?;
    }
    let paths = Paths(Arc::new(crate::runs::SessionRuns));
    let store = Store::new(paths, &found.work_dir)?;
    let original = "# comments stay\nautomation: cluaiz.automation/1\nname: news\nsteps: []\n";
    let changed = "{\"automation\":\"cluaiz.automation/1\",\"name\":\"news\",\"steps\":[{\"set\":{\"value\":2}}]}";
    let project = store.project_text();
    let automation = json!({"name":"news"});
    let trigger_owner = cluaiz_automation::trigger::Owner { paths: &store.paths, project: &project, automation: &automation };
    use cluaiz_automation::trigger::state as triggers;
    let now = chrono::Utc::now();
    use cluaiz_automation::journal::{RunStore, RunRecord, RunStatus};
    let runs = crate::runs::SessionRuns;
let mut record: RunRecord = serde_json::from_value(json!({"run_id":"run_shared","automation":"news","project":project,"hash":"fixture","status":"queued","trigger":{},"inputs":{},"outputs":null,"error":null,"waiting_for":null,"created_at":now.to_rfc3339(),"started_at":null,"finished_at":null,"running_ms":0,"steps_done":0,"task_id":null,"parent":null,"rerun_of":null,"dry_run":false}))?;
    record.project_id = Some(found.project.id.clone());
    match phase.as_deref() {
        Some("create") => {
            let parent = crate::runs::automation_session(&project, "news");
            config::set_route(&parent, Some(&found.project.id))?;
            config::record_store("replica")?.set_header(&parent, cluaiz_agents::memory::HeaderChange {
                kind: Some(Some("automation".into())), org_id: Some(Some("org_u_owner".into())), ..Default::default()
            })?;
            runs.save(&record)?;
            assert_eq!(config::resolve_session(&crate::runs::run_session(&record.key())).primary, "replica");
            assert_eq!(config::record_store("replica")?.header(&crate::runs::run_session(&record.key()))?.context("project run header")?.project_id.as_deref(), Some(found.project.id.as_str()));
            runs.append(&record.key(), "run_created", json!({"automation":automation,"trigger":{}}))?;
            triggers::count(&trigger_owner, "tick", triggers::Count::Runs)?;
            triggers::set_last_planned(&trigger_owner, "tick", now)?;
            assert!(triggers::first_time(&trigger_owner, "tick", "event", 600_000, now)?);
            let path = store.save("news", Format::Yaml, original)?;
            assert_eq!(std::fs::read_to_string(path)?, original);
            store.set_settings(
                "news",
                &json!({"enabled":true,"permissions":{"methods":["fs.read"]}}),
            )?;
            state::keep_previous(
                &store.paths,
                &store.project_text(),
                "news",
                &[("value".into(), json!(1))],
            )?;
            state::keep_idempotent(
                &store.paths,
                &store.project_text(),
                "news",
                "step-key",
                &json!({"value":1}),
            )?;
        }
        Some("edit") => {
            assert!(crate::runs::projects()?.contains(&project));
            let mut record = runs.list()?.into_iter().find(|record| record.run_id == "run_shared").context("other-home run")?;
            assert_eq!(runs.events(&record.key())?.len(), 1);
            let mut replay_run = record.clone();
            replay_run.run_id = "run_steps".into();
            runs.save(&replay_run)?;
            write_steps(&replay_run)?;
            check_step_replay(&replay_run)?;
            runs.remove(&replay_run.key())?;
            record.status = RunStatus::Succeeded;
            record.outputs = json!({"shared":2});
            runs.save(&record)?;
            runs.append(&record.key(), "run_ended", json!({"status":"succeeded"}))?;
            assert_eq!(triggers::of(&trigger_owner, "tick")?["counts"]["runs"], 1);
            assert!(triggers::last_planned(&trigger_owner, "tick")?.is_some());
            assert!(!triggers::first_time(&trigger_owner, "tick", "event", 600_000, now)?);
            triggers::count(&trigger_owner, "tick", triggers::Count::Runs)?;
            assert!(!store.dir().join("news.yaml").exists());
            assert_eq!(
                store.find("news")?.context("other home definition")?.text,
                original
            );
            assert_eq!(store.settings("news")?["enabled"], true);
            assert_eq!(
                state::previous(&store.paths, &store.project_text(), "news")?["value"],
                1
            );
            assert_eq!(
                state::idempotent_output(&store.paths, &store.project_text(), "news", "step-key")?,
                Some(json!({"value":1}))
            );
            state::keep_previous(
                &store.paths,
                &store.project_text(),
                "news",
                &[("value".into(), json!(2))],
            )?;
            state::keep_idempotent(
                &store.paths,
                &store.project_text(),
                "news",
                "step-key",
                &json!({"value":2}),
            )?;
            store.save("news", Format::Json, changed)?;
            store.set_settings("news", &json!({"enabled":false,"permissions":null}))?;
            assert_eq!(store.list()?.len(), 1);
            assert!(store.dir().join("news.json").is_file());
        }
        Some("remove") => {
            let record = runs.list()?.into_iter().find(|record| record.run_id == "run_shared").context("updated run")?;
            assert_eq!(record.status, RunStatus::Succeeded);
            assert_eq!(record.outputs["shared"], 2);
            assert_eq!(runs.events(&record.key())?.len(), 2);
            runs.remove(&record.key())?;
            assert_eq!(triggers::of(&trigger_owner, "tick")?["counts"]["runs"], 2);
            assert_eq!(
                std::fs::read_to_string(store.dir().join("news.yaml"))?,
                original
            );
            let file = store.find("news")?.context("new definition")?;
            assert_eq!(file.text, changed);
            assert_eq!(store.settings("news")?["enabled"], false);
            assert_eq!(
                state::previous(&store.paths, &store.project_text(), "news")?["value"],
                2
            );
            assert_eq!(
                state::idempotent_output(&store.paths, &store.project_text(), "news", "step-key")?,
                Some(json!({"value":2}))
            );
            store.remove(&file)?;
            store.forget("news")?;
            assert!(store.list()?.is_empty());
            assert!(!store.dir().join("news.yaml").exists());
        }
        Some("negative") => {
            assert!(runs.list()?.is_empty());
            assert!(triggers::read(&trigger_owner)?.is_empty());
            assert!(triggers::first_time(&trigger_owner, "tick", "event", 600_000, now)?);
            assert!(store.dir().join("news.json").is_file());
            assert!(store.list()?.is_empty());
            assert_eq!(store.settings("news")?["enabled"], false);
            assert!(state::previous(&store.paths, &store.project_text(), "news")?.is_empty());
            assert!(state::idempotent_output(
                &store.paths,
                &store.project_text(),
                "news",
                "step-key"
            )?
            .is_none());
            assert!(store.save("../escape", Format::Json, changed).is_err());
            let key = format!("{}/../escape.yaml", found.project.id);
            records::put("automation", &key, "org_u_owner", original)?;
            assert!(store.list().is_err());
            records::delete("automation", &key)?;
            let mut down = settings.clone();
            let spec = down.stores.get_mut("db").context("db")?;
            spec.kind = "plugin".into();
            spec.url = Some("http://127.0.0.1:1".into());
            down.save()?;
            // Only the store of the users is away: the project's own store is enough
            assert!(store.list()?.is_empty());
            assert_eq!(store.settings("news")?["enabled"], false);
            down.projects.insert(
                found.project.id.clone(),
                serde_json::from_value(json!({"primary":"db","replicas":["replica"]}))?,
            );
            down.save()?;
            assert!(store.list().is_err() && store.settings("news").is_err());
            assert!(triggers::read(&trigger_owner).is_err());
            assert!(runs.list().is_err());
            assert!(triggers::first_time(&trigger_owner, "tick", "event", 600_000, now).is_err());
            assert!(state::previous(&store.paths, &store.project_text(), "news").is_err());
            assert!(state::idempotent_output(
                &store.paths,
                &store.project_text(),
                "news",
                "step-key"
            )
            .is_err());
            // The project is known here, so a save waits for its store
            store.save("waiting", Format::Yaml, "name: waiting\nsteps: []")?;
            down.stores.insert(
                "directory".into(),
                settings
                    .stores
                    .get("db")
                    .context("healthy directory spec")?
                    .clone(),
            );
            down.default.primary = Some("directory".into());
            down.projects.insert(
                found.project.id.clone(),
                serde_json::from_value(json!({"primary":"db","replicas":["replica"]}))?,
            );
            down.save()?;
            assert!(store.list().is_err());
            store
                .save("queued", Format::Yaml, "name: queued\nsteps: []")
                .context("enqueue with healthy directory and offline project store")?;
            assert!(store.dir().join("queued.yaml").is_file());
            settings.save()?;
            assert!(store.find("queued")?.is_some() && store.find("waiting")?.is_some());
        }
        Some("native") => {
            runs.save(&record)?;
            runs.append(&record.key(), "run_created", json!({"automation":automation,"trigger":{}}))?;
            assert_eq!(runs.list()?.len(), 1);
            assert_eq!(runs.events(&record.key())?.len(), 1);
            runs.remove(&record.key())?;
            assert!(runs.list()?.is_empty());
            store.save("news", Format::Yaml, original)?;
            store.set_settings("news", &json!({"enabled":true}))?;
            assert_eq!(
                store.find("news")?.context("native definition")?.text,
                original
            );
            assert_eq!(store.settings("news")?["enabled"], true);
            let state_barrier = Arc::new(std::sync::Barrier::new(2));
            std::thread::scope(|scope| -> Result<()> {
                let first = {
                    let barrier = state_barrier.clone();
                    let store = &store;
                    scope.spawn(move || {
                        barrier.wait();
                        state::keep_previous(
                            &store.paths,
                            &store.project_text(),
                            "news",
                            &[("first".into(), json!(1))],
                        )
                    })
                };
                let second = scope.spawn(|| {
                    state_barrier.wait();
                    state::keep_previous(
                        &store.paths,
                        &store.project_text(),
                        "news",
                        &[("second".into(), json!(2))],
                    )
                });
                first
                    .join()
                    .map_err(|_| anyhow::anyhow!("state writer panicked"))??;
                second
                    .join()
                    .map_err(|_| anyhow::anyhow!("state writer panicked"))??;
                Ok(())
            })?;
            let previous = state::previous(&store.paths, &store.project_text(), "news")?;
            assert_eq!(previous["first"], 1);
            assert_eq!(previous["second"], 2);
            let barrier = Arc::new(std::sync::Barrier::new(2));
            std::thread::scope(|scope| -> Result<()> {
                let first = {
                    let barrier = barrier.clone();
                    let store = &store;
                    scope.spawn(move || -> std::io::Result<_> {
                        barrier.wait();
                        store.save("news", Format::Json, changed)
                    })
                };
                let second = scope.spawn(|| -> std::io::Result<_> {
                    barrier.wait();
                    store.save("news", Format::Yaml, original)
                });
                first
                    .join()
                    .map_err(|_| anyhow::anyhow!("save panicked"))??;
                second
                    .join()
                    .map_err(|_| anyhow::anyhow!("save panicked"))??;
                Ok(())
            })?;
            assert_eq!(store.list()?.len(), 1);
            store.remove(&store.find("news")?.context("native saved")?)?;
            store.forget("news")?;
            assert!(store.list()?.is_empty());
            assert!(state::previous(&store.paths, &store.project_text(), "news")?.is_empty());
            store.save("news", Format::Yaml, original)?;
            store.set_settings("news", &json!({"enabled":true}))?;
            record.folder = Some(store.dir().to_string_lossy().into_owned());
            runs.save(&record)?;
            write_steps(&record)?;
            let renamed = projects.update(&found.project.id, found.project.revision, Some("Renamed automation"), None)?;
            store.save("news", Format::Json, changed)?;
            assert_eq!(found.work_dir, renamed.work_dir, "a name moves nothing");
            assert!(renamed.work_dir.join(".agents/automations/news.json").is_file());
            assert_eq!(store.find("news")?.context("renamed definition")?.text, changed);
            assert_eq!(store.settings("news")?["enabled"], true);
            runs.save(&record)?;
            let kept = runs.list()?.into_iter().find(|item| item.run_id == record.run_id).context("renamed run")?;
            assert_eq!(kept.project, renamed.work_dir.to_string_lossy());
            assert_eq!(kept.folder.as_deref().map(std::path::Path::new), Some(renamed.work_dir.join(".agents").join("automations").as_path()));
            assert_eq!(kept.key(), record.key());
            check_step_replay(&kept)?;

            // Neither a valid first definition nor its settings may be replaced
            // when a later row in the same restore belongs to another organisation.
            let local = cluaiz_agents::workspace::record_copy::projects(None)?;
            let project_id = &found.project.id;
            for (kind, suffix, replacement) in [
                ("automation", "news.json", "{}"),
                ("automation_run", "news/settings.json", r#"{"enabled":false}"#),
            ] {
                let rows = [
                    (format!("{project_id}/{suffix}"), "org_u_owner".into(), replacement.into()),
                    (format!("{project_id}/{suffix}"), "org_other".into(), replacement.into()),
                ];
                let error = crate::record_copy::restore(kind, &local, &rows).expect_err("foreign owner");
                assert!(error.to_string().contains("Invalid automation owner"));
                assert_eq!(std::fs::read_to_string(renamed.work_dir.join(".agents/automations/news.json"))?, changed);
                assert_eq!(store.settings("news")?["enabled"], true);
            }

            let native = config::named_store(config::FILES)?;
            let session = crate::runs::automation_session(&store.scope_text(), "news");
            let before = native.header(&session)?.context("native automation header")?;
            native.set_header(&session, cluaiz_agents::memory::HeaderChange {
                org_id: Some(Some("org_other".into())), ..Default::default()
            })?;
            // What a header says of an organisation does not count: an automation's is its project's
            let moved = native.header(&session)?.context("changed header")?;
            assert_eq!(cluaiz_agents::memory::directory::org_of(&moved), "org_u_owner");
            let kept = store.settings("news")?.to_string();
            for (kind, suffix, replacement) in [
                ("automation", "news.json", changed),
                ("automation_run", "news/settings.json", kept.as_str()),
            ] {
                let rows = [(format!("{project_id}/{suffix}"), "org_u_owner".into(), replacement.into())];
                assert!(crate::record_copy::restore(kind, &local, &rows)?);
                assert_eq!(std::fs::read_to_string(renamed.work_dir.join(".agents/automations/news.json"))?, changed);
                assert_eq!(store.settings("news")?["enabled"], true);
            }
            native.set_header(&session, cluaiz_agents::memory::HeaderChange {
                org_id: Some(before.org_id), ..Default::default()
            })?;
            let unregistered = root.join("old-workspace");
            std::fs::create_dir_all(&unregistered)?;
            let old_store = Store::new(store.paths.clone(), &unregistered)?;
            old_store.save("news", Format::Yaml, original)?;
            old_store.set_settings("news", &json!({"enabled":false,"project":old_store.project_text()}))?;
            let report = cluaiz_agents::memory::backends::copy_records::copy_records_for_workspace(
                "files", "db", Some(&unregistered.canonicalize()?), crate::record_copy::rows,
            )?;
            assert_eq!(report["copied"]["automation"], 2);
            assert_eq!(report["copied"]["automation_run"], 2);
            assert_eq!(report["not_copied"], json!([]));
            let db = config::named_store("db")?;
            let key = format!("{}/news.json", found.project.id);
            let copied: Value = serde_json::from_str(&db.record("automation", &key)?.context("copied automation")?)?;
            assert_eq!(copied["body"], changed);
            let key = format!("{}/news/settings.json", found.project.id);
            let copied: Value = serde_json::from_str(&db.record("automation_run", &key)?.context("copied settings")?)?;
            let saved: Value = serde_json::from_str(copied["body"].as_str().context("settings body")?)?;
            assert_eq!(saved["enabled"], true);
            let id = crate::records::record_project_id(&old_store.scope_text())?;
            let key = format!("{id}/news.yaml");
            let copied: Value = serde_json::from_str(&db.record("automation", &key)?.context("unregistered automation")?)?;
            assert_eq!(copied["body"], original);
            let state_file = runs.state_dir(&store.scope_text(), "news").join("settings.json");
            std::fs::remove_file(&state_file)?;
            std::fs::remove_file(renamed.work_dir.join(".agents/automations/news.json"))?;
            let restored = cluaiz_agents::memory::backends::copy_records::copy_with_extensions(
                "db", "files", Some(&unregistered.canonicalize()?), crate::record_copy::rows, crate::record_copy::restore,
            )?;
            assert_eq!(restored["not_copied"], json!([]));
            assert_eq!(restored["copied"]["automation"], 2);
            assert_eq!(restored["copied"]["automation_run"], 2);
            assert_eq!(std::fs::read_to_string(renamed.work_dir.join(".agents/automations/news.json"))?, changed);
            assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(state_file)?)?, saved);
            projects.remove(&found.project.id)?;
            assert!(runs.list()?.iter().any(|item| item.run_id == record.run_id));
        }
        _ => anyhow::bail!("Unknown phase"),
    }
    for kind in ["automation", "automation_run"] {
        config::record_store("replica")?.records(kind)?;
    }
    Ok(())
}
