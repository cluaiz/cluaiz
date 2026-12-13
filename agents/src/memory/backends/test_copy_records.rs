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
        "stores": {"a": {"kind": "sql", "url": url("a.db")}, "b": {"kind": "sql", "url": url("b.db")}},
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
    for kind in ["project_memory", "automation", "automation_run"] {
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
    Ok(())
}
