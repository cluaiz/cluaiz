use super::*;
use crate::memory::backends::config::StorageConfig;
use crate::memory::notes::NoteStore;

#[test]
fn whole_store_copy_moves_native_notes_to_databases_and_back() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::copy_records::tests::whole_store_copy_moves_native_notes_to_databases_and_back")? { return Ok(()); }
    let root = crate::memory::memory_root().join("copy-records");
    std::fs::create_dir_all(&root)?;
    let url = |name: &str| format!("sqlite:{}", root.join(name).to_string_lossy().replace('\\', "/"));
    let config: StorageConfig = serde_json::from_value(json!({
        "stores": {
            "a": {"kind": "sql", "url": url("a.db")}, "b": {"kind": "sql", "url": url("b.db")},
            "archive": {"kind": "files", "url": root.join("archive")}
        },
        "default": {"primary": "files"}
    }))?;
    config.save()?;
    let notes = NoteStore::shared();
    let kept = notes.add("copied fact", "global", None, "confirmed", false, "user", vec![], 0)?;
    let gone = notes.add("removed fact", "global", None, "confirmed", false, "user", vec![], 0)?;
    notes.forget(&gone.id, "invalidated", "user", 0)?;

    // files -> database: native notes and the id sequence become envelopes
    let report = copy_records("files", "a")?;
    println!("files -> a: {report}");
    assert_eq!(report["copied"]["note"], 1);
    assert_eq!(report["copied"]["note_sequence"], 1);
    assert_eq!(report["copied"]["project_memory"], 0);
    for kind in ["automation", "automation_run"] {
        assert!(report["not_copied"].as_array().context("not_copied")?.contains(&json!(kind)), "{kind} is reported, not dropped silently");
    }
    assert_eq!(report["copied"]["prompt"], 0);
    let a = config::named_store("a")?;
    let rows = records::envelopes(a.as_ref(), "note")?;
    assert_eq!(rows.len(), 1);
    assert_eq!(serde_json::from_str::<notes::Note>(&rows[0].2)?, kept);
    assert_eq!(records::envelopes(a.as_ref(), "note_sequence")?[0].2, "2");

    // database -> database: every kind, envelopes unchanged
    let report = copy_records("a", "b")?;
    println!("a -> b: {report}");
    assert_eq!(report["copied"].as_object().context("copied")?.len(), records::KINDS.len());
    assert!(report["not_copied"].as_array().context("not_copied")?.is_empty());
    let b = config::named_store("b")?;
    assert_eq!(records::envelopes(b.as_ref(), "note")?, rows);

    // database -> files: an edit made in the database comes back into the native file
    let mut edited = kept.clone();
    edited.text = "edited in the database".into();
    records::put_envelope(b.as_ref(), "note", &edited.id, &rows[0].1, &serde_json::to_string(&edited)?)?;
    let report = copy_records("b", "files")?;
    println!("b -> files: {report}");
    assert_eq!(notes.native_snapshot()?, (vec![edited], 2));

    // A destination with a higher counter may have already issued and purged those note IDs.
    records::put_envelope(b.as_ref(), "note_sequence", "highest", &rows[0].1, "12")?;
    copy_records("files", "b")?;
    assert_eq!(records::envelopes(b.as_ref(), "note_sequence")?[0].2, "12");

    check_switch_to_files(b.as_ref())?;
    records::put_envelope(b.as_ref(), "automation_run", "p/run", &rows[0].1, "{}")?;
    assert!(check_switch_to_files(b.as_ref()).unwrap_err().to_string().contains("automation_run"));

    let archive = config::named_store("archive")?;
    records::put_envelope(archive.as_ref(), "automation", "archive/flows/news.yaml", "archive-org", "archived body")?;
    let report = copy_records("archive", "b")?;
    assert_eq!(report["copied"]["note"], 0);
    assert_eq!(report["copied"]["automation"], 1);
    assert_eq!(records::envelopes(b.as_ref(), "automation")?[0].2, "archived body");
    assert!(copy_records("files", "files").is_err(), "two native sides are refused");
    assert!(copy_records("a", "missing").is_err(), "an unknown store is refused");
    Ok(())
}

#[test]
fn prompt_overrides_and_their_history_copy_both_ways() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::copy_records::tests::prompt_overrides_and_their_history_copy_both_ways")? { return Ok(()); }
    let root = crate::memory::memory_root().join("copy-prompts");
    std::fs::create_dir_all(&root)?;
    let config: StorageConfig = serde_json::from_value(json!({
        "stores": {"a": {"kind": "sql", "url": format!("sqlite:{}", root.join("a.db").to_string_lossy().replace('\\', "/"))}},
        "default": {"primary": "files"}
    }))?;
    config.save()?;
    let prompts = cluaiz_core::prompts::Store::current();
    let id = prompts.list().first().context("a default prompt")?.id.clone();
    prompts.set(&id, "first override").map_err(anyhow::Error::msg)?;
    prompts.set(&id, "second override").map_err(anyhow::Error::msg)?;
    let native = prompts.native_records().map_err(anyhow::Error::msg)?;
    assert_eq!(native.len(), 1);
    assert_eq!(native[0].1.text.as_deref(), Some("second override"));
    assert_eq!(native[0].1.history.len(), 1, "the first override went into the history");

    let report = copy_records("files", "a")?;
    println!("prompts files -> a: {}", report["copied"]["prompt"]);
    assert_eq!(report["copied"]["prompt"], 1);
    let a = config::named_store("a")?;
    let rows = records::envelopes(a.as_ref(), "prompt")?;
    let stored: cluaiz_core::prompts::OverrideRecord = serde_json::from_str(&rows[0].2)?;
    assert_eq!((stored.text.as_deref(), stored.history.len()), (Some("second override"), 1));

    // Back into the files after the override was reset there: the copy brings it back
    prompts.reset(&id).map_err(anyhow::Error::msg)?;
    assert!(!prompts.get(&id).context("prompt")?.overridden);
    copy_records("a", "files")?;
    let back = prompts.get(&id).context("prompt")?;
    println!("prompts a -> files: overridden={} text={:?}", back.overridden, back.text);
    assert!(back.overridden);
    assert_eq!(back.text, "second override");
    records::put_envelope(a.as_ref(), "prompt", &format!("foreign/{id}"), "foreign", &rows[0].2)?;
    assert!(copy_records("a", "files").unwrap_err().to_string().contains("another organisation"));
    Ok(())
}

#[test]
fn linked_project_facts_copy_with_their_native_location() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::copy_records::tests::linked_project_facts_copy_with_their_native_location")? { return Ok(()); }
    let root = crate::memory::memory_root().join("project-copy");
    std::fs::create_dir_all(&root)?;
    let mut settings: StorageConfig = serde_json::from_value(json!({
        "stores": {"db": {"kind": "sql", "url": format!("sqlite:{}", root.join("copy.db").to_string_lossy().replace('\\', "/"))}},
        "default": {"primary": "files"}
    }))?;
    settings.save()?;
    let (found, _) = crate::workspace::projects::Projects::shared().link("u_owner", &root, Some("Linked project"), None)?;
    for (base, name, text) in [
        (&found.work_dir, "shared", "shared fact"),
        (&found.work_dir, "secret", "shadowed fact"),
        (&found.folder, "secret", "private fact"),
    ] {
        let dir = base.join(".agents").join("memory");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{name}.md")), format!("---\nname: {name}\n---\n{text}\n"))?;
    }
    let report = copy_records("files", "db")?;
    assert_eq!(report["copied"]["project_memory"], 2);
    settings.default.primary = Some("db".into());
    settings.save()?;
    let home = crate::workspace::Homes { project: Some(&found.folder), ..Default::default() };
    let view = crate::workspace::Workspace::scan(&found.work_dir, home, &[]);
    assert!(view.memory_error.is_none(), "{:?}", view.memory_error);
    let public = view.memory.iter().find(|item| item.name == "shared").context("public fact")?;
    let private = view.memory.iter().find(|item| item.name == "secret").context("private fact")?;
    assert_eq!(public.body().map_err(anyhow::Error::msg)?, "shared fact");
    assert_eq!(private.body().map_err(anyhow::Error::msg)?, "private fact");
    assert!(public.path.starts_with(&found.work_dir));
    assert!(private.path.starts_with(&found.folder));

    let mut moved = serde_json::to_value(&found.project)?;
    moved["path"] = json!(found.folder);
    let org = directory::personal_org(directory::LOCAL_USER);
    assert!(crate::workspace::projects::Projects::shared().merge_native(&found.project.id, &org, &moved.to_string()).is_err());
    let local = record_copy::projects(None)?;
    let key = format!("{}/secret", found.project.id);
    assert!(record_copy::restore_fact(&local, &key, &org, "---\nname: secret\n---\npublic", false)
        .unwrap_err().to_string().contains("shadows"));
    std::fs::remove_file(&private.path)?;
    std::fs::remove_file(&public.path)?;
    let restored = copy_records("db", "files")?;
    assert_eq!(restored["copied"]["project_memory"], 2);
    assert!(std::fs::read_to_string(&public.path)?.contains("shared fact"));
    assert!(std::fs::read_to_string(&private.path)?.contains("private fact"));
    assert!(std::fs::read_to_string(found.work_dir.join(".agents/memory/secret.md"))?.contains("shadowed fact"));

    // A project routed to the destination DB can have a stale native mirror.
    settings.default.primary = Some("files".into());
    settings.projects.insert(found.project.id.clone(), serde_json::from_value(json!({"primary":"db"}))?);
    settings.save()?;
    std::fs::write(&public.path, "---\nname: shared\n---\nstale native fact\n")?;
    let report = copy_records("files", "db")?;
    assert_eq!(report["copied"]["project_memory"], 0);
    let after = crate::workspace::Workspace::scan(&found.work_dir, home, &[]);
    let public = after.memory.iter().find(|item| item.name == "shared").context("database fact")?;
    assert_eq!(public.body().map_err(anyhow::Error::msg)?, "shared fact");
    Ok(())
}
