use super::*;
use super::super::config;
use serde_json::json;
use std::sync::Arc;
use crate::memory::EventStore;

fn stores() -> Result<(Arc<dyn EventStore>, Arc<dyn EventStore>, Arc<dyn EventStore>)> {
    let root = crate::memory::memory_root().join("record-copy");
    std::fs::create_dir_all(&root)?;
    let settings: StorageConfig = serde_json::from_value(json!({"stores":{
        "source":{"kind":"files","url":root.join("source").to_string_lossy()},
        "sql":{"kind":"sql","url":format!("sqlite:{}",root.join("records.db").to_string_lossy().replace('\\',"/"))},
        "target":{"kind":"files","url":root.join("target").to_string_lossy()}
    }}))?;
    settings.save()?;
    Ok((config::record_store("source")?,config::record_store("sql")?,config::record_store("target")?))
}

#[test]
fn named_backends_preserve_all_engine_record_envelopes() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::records::copy_tests::named_backends_preserve_all_engine_record_envelopes")? { return Ok(()); }
    let (source, sql, target) = stores()?;
    assert_eq!(KINDS.iter().collect::<std::collections::BTreeSet<_>>().len(), KINDS.len());
    for kind in KINDS {
        let body = format!("---\nname: literal\n---\n{kind}: non-ASCII नमस्ते\n");
        let envelope = json!({"id":"entry","org_id":"org_copy","body":body,"extra":{"kept":true,"number":7}});
        source.put_record(kind,"entry","org_copy",&envelope.to_string())?;
        assert_eq!(copy_kind(&*source,&*sql,kind)?,1);
        assert_eq!(copy_kind(&*sql,&*target,kind)?,1);
        let actual: serde_json::Value = serde_json::from_str(&target.record(kind,"entry")?.context("copied record")?)?;
        assert_eq!(actual,envelope);
        assert_eq!(copy_kind(&*source,&*sql,kind)?,1); // Repeating the copy replaces by id, not duplicates.
        assert_eq!(sql.records(kind)?.len(),1);
    }
    println!("{} Engine record kinds round-tripped through named files and SQLite",KINDS.len());
    Ok(())
}

#[test]
fn copy_keeps_the_highest_note_number_and_rejects_corruption() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::records::copy_tests::copy_keeps_the_highest_note_number_and_rejects_corruption")? { return Ok(()); }
    let (source, sql, _) = stores()?;
    let counter = |number:&str| json!({"id":"highest","org_id":"org_copy","body":number,"extra":"preserve source metadata"}).to_string();
    source.put_record("note_sequence","highest","org_copy",&counter("5"))?;
    sql.put_record("note_sequence","highest","org_copy",&counter("100"))?;
    assert_eq!(copy_kind(&*source,&*sql,"note_sequence")?,1);
    let copied: serde_json::Value = serde_json::from_str(&sql.record("note_sequence","highest")?.context("counter")?)?;
    assert_eq!(copied["body"],"100");
    assert_eq!(copied["extra"],"preserve source metadata");
    source.put_record("note_sequence","highest","org_copy",&counter("101"))?;
    copy_kind(&*source,&*sql,"note_sequence")?;
    let copied: serde_json::Value = serde_json::from_str(&sql.record("note_sequence","highest")?.context("counter")?)?;
    assert_eq!(copied["body"],"101");
    source.put_record("note_sequence","highest","org_copy",&counter("invalid"))?;
    assert!(copy_kind(&*source,&*sql,"note_sequence").is_err());
    assert_eq!(serde_json::from_str::<serde_json::Value>(&sql.record("note_sequence","highest")?.context("counter")?)?["body"],"101");
    assert!(copy_kind(&*source,&*sql,"../invalid").is_err());
    Ok(())
}

#[test]
fn invalid_record_identity_fails_before_target_writes() -> Result<()> {
    if !crate::memory::test_home::run("memory::backends::records::copy_tests::invalid_record_identity_fails_before_target_writes")? { return Ok(()); }
    let (source, sql, _) = stores()?;
    source.put_record("note","actual_id","org_copy",&json!({"id":"other_id","org_id":"org_copy","body":"must not move"}).to_string())?;
    assert!(copy_kind(&*source,&*sql,"note").is_err());
    assert!(sql.records("note")?.is_empty());
    source.delete_record("note","actual_id")?;
    source.put_record("note","bad_shape","org_copy","[]")?;
    assert!(copy_kind(&*source,&*sql,"note").is_err());
    assert!(sql.records("note")?.is_empty());
    Ok(())
}
