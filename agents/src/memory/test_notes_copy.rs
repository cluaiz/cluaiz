use super::*;
use anyhow::Result;
use super::super::backends::config::StorageConfig;
use serde_json::json;

#[test]
fn native_notes_copy_ignores_primary_and_preserves_deleted_ids() -> Result<()> {
    if !super::super::test_home::run("memory::notes::copy_tests::native_notes_copy_ignores_primary_and_preserves_deleted_ids")? { return Ok(()); }
    let root = super::super::memory_root().join("native-note-copy");
    let source = NoteStore::new(root.join("source/notes.jsonl"));
    let first = source.add("literal --- text", "global", None, "confirmed", false, "user", vec![], 0)?;
    let removed = source.add("removed", "global", None, "confirmed", false, "user", vec![], 0)?;
    source.forget(&removed.id, "invalidated", "user", 0)?;
    let (snapshot, highest) = source.native_snapshot()?;
    assert_eq!(snapshot, vec![first.clone()]);
    assert_eq!(highest, 2);
    let mut config: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":format!("sqlite:{}",root.join("primary.db").to_string_lossy().replace('\\',"/"))}},"default":{"primary":"db"}}))?;
    config.save()?;
    assert!(source.all()?.is_empty());
    assert_eq!(source.native_snapshot()?.0, snapshot);
    let target = NoteStore::new(root.join("target/notes.jsonl"));
    let mut existing = first.clone();
    existing.id = "n:100".into();
    existing.text = "keep target-only note".into();
    target.merge_native(&[existing.clone()], 100)?;
    target.merge_native(&snapshot, highest)?;
    target.merge_native(&snapshot, highest)?;
    let (actual, sequence) = target.native_snapshot()?;
    assert_eq!(actual, vec![first.clone(), existing.clone()]);
    assert_eq!(sequence, 100);
    let mut edited = first.clone();
    edited.text = "updated existing id".into();
    target.merge_native(&[edited.clone()], highest)?;
    assert_eq!(target.native_snapshot()?, (vec![edited, existing], 100));
    assert!(target.all()?.is_empty()); // The explicit native merge did not write to the configured database.
    config.default.primary = Some(super::super::backends::config::FILES.into());
    config.save()?;
    assert_eq!(target.add("next", "global", None, "confirmed", false, "user", vec![], 0)?.id, "n:101");
    println!("Native snapshot/merge preserved deleted id2, target-only id100 and next id101 with a different configured primary");
    Ok(())
}

#[test]
fn native_note_copy_rejects_corruption_without_replacing_target() -> Result<()> {
    if !super::super::test_home::run("memory::notes::copy_tests::native_note_copy_rejects_corruption_without_replacing_target")? { return Ok(()); }
    let root = super::super::memory_root().join("bad-native-note-copy");
    let store = NoteStore::new(root.join("notes.jsonl"));
    let note = store.add("preserve", "global", None, "confirmed", false, "user", vec![], 0)?;
    let original = std::fs::read(&store.path)?;
    for id in ["../bad", "n:0", "n:01", "n:invalid"] {
        let mut invalid = note.clone(); invalid.id = id.into();
        assert!(store.merge_native(&[invalid], 1).is_err());
        assert_eq!(std::fs::read(&store.path)?, original);
    }
    for sequence in ["", "bad", "-1"] {
        std::fs::write(store.seq_path(), sequence)?;
        assert!(store.native_snapshot().is_err());
        assert!(store.merge_native(&[note.clone()], 1).is_err());
        assert_eq!(std::fs::read(&store.path)?, original);
    }
    std::fs::write(store.seq_path(), "1")?;
    std::fs::write(&store.path, b"broken JSON\n")?;
    assert!(store.native_snapshot().is_err());
    assert!(store.merge_native(&[note.clone()], 1).is_err());
    assert_eq!(std::fs::read(&store.path)?, b"broken JSON\n");
    let absent = NoteStore::new(root.join("absent/notes.jsonl"));
    assert_eq!(absent.native_snapshot()?, (Vec::new(), 0));
    std::fs::create_dir_all(&absent.path)?;
    assert!(absent.native_snapshot().is_err()); // A directory where the notes file belongs is an I/O error, not empty notes.
    let blocked = NoteStore::new(root.join("blocked/notes.jsonl"));
    std::fs::create_dir_all(blocked.seq_path().with_extension("seq.tmp"))?;
    assert!(blocked.merge_native(&[note], 1).is_err());
    assert!(!blocked.path.exists());
    Ok(())
}
