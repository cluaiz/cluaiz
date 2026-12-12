use super::*;
use super::super::backends::config::{self, StorageConfig};

fn line(id: &str, date: &str, input: u64) -> Value {
    json!({"id":id,"ts":format!("{date}T10:00:00Z"),"kind":"model_call","org":"org_copy","user":"u_copy","model":"test","input_tokens":input,"extra":{"kept":true}})
}

#[test]
fn native_activity_copy_merges_ids_and_rebuilds_dates_and_totals() -> Result<()> {
    if !crate::memory::test_home::run("memory::activity::copy_tests::native_activity_copy_merges_ids_and_rebuilds_dates_and_totals")? { return Ok(()); }
    let home = crate::memory::memory_root().join("native-activity-copy");
    let source = home.join("source");
    TEST_ROOT.with(|root| *root.borrow_mut()=Some(source.clone()));
    write(line("a", "2026-12-01", 100))?;
    write(line("b", "2026-12-02", 20))?;
    let snapshot = native_snapshot()?;
    assert_eq!(snapshot.len(),2);
    let mut settings: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":format!("sqlite:{}",home.join("activity.db").to_string_lossy().replace('\\',"/"))}},"default":{"primary":"db"}}))?;
    settings.save()?;
    assert!(day("2026-12-01")?.is_empty());
    assert_eq!(native_snapshot()?,snapshot);
    let target=home.join("target");
    TEST_ROOT.with(|root| *root.borrow_mut()=Some(target.clone()));
    let target_only=line("c","2026-11-01",7);
    merge_native(&[target_only.clone()])?;
    merge_native(&snapshot)?;
    merge_native(&snapshot)?;
    assert_eq!(native_snapshot()?.len(),3);
    assert!(native_snapshot()?.contains(&target_only));
    let moved=line("a","2027-01-01",55);
    merge_native(&[moved.clone()])?;
    assert!(native_snapshot()?.contains(&moved));
    assert_eq!(std::fs::read_to_string(target.join("2026-12/2026-12-01.jsonl"))?,"");
    assert!(config::named_store("db")?.records("activity")?.is_empty());
    settings.default.primary=Some(config::FILES.into()); settings.save()?;
    assert!(day("2026-12-01")?.is_empty());
    assert_eq!(day("2027-01-01")?,vec![moved]);
    assert_eq!(month("2026-12")?["input_tokens"],20);
    assert_eq!(month("2027-01")?["input_tokens"],55);
    assert_eq!(month("2026-11")?["input_tokens"],7);
    assert_eq!(overview()?["actions"],3);
    assert_eq!(overview()?["input_tokens"],82);
    TEST_ROOT.with(|root| *root.borrow_mut()=None);
    Ok(())
}

#[test]
fn native_activity_copy_rejects_corruption_before_writes() -> Result<()> {
    if !crate::memory::test_home::run("memory::activity::copy_tests::native_activity_copy_rejects_corruption_before_writes")? { return Ok(()); }
    let target=crate::memory::memory_root().join("bad-native-activity");
    TEST_ROOT.with(|root| *root.borrow_mut()=Some(target.clone()));
    let original=line("a","2026-12-01",10);
    merge_native(&[original.clone()])?;
    let path=target.join("2026-12/2026-12-01.jsonl");
    let bytes=std::fs::read(&path)?;
    for bad in [json!({}),json!({"id":"bad","ts":"../escape","org":"org_copy"}),json!({"id":"bad","ts":"2026-12-01T10:00:00Z"})] {
        assert!(merge_native(&[bad]).is_err());
        assert_eq!(std::fs::read(&path)?,bytes);
    }
    assert!(merge_native(&[original.clone(),original.clone()]).is_err());
    assert_eq!(std::fs::read(&path)?,bytes);
    assert!(merge_native(&[line("overflow","2026-12-01",u64::MAX)]).is_err());
    assert_eq!(std::fs::read(&path)?,bytes);
    std::fs::write(&path,format!("{}\n{}\n",original,original))?;
    assert!(native_snapshot().is_err());
    std::fs::write(&path,format!("{}\n",line("a","2026-12-02",10)))?;
    assert!(native_snapshot().is_err());
    std::fs::write(&path,"broken JSON\n")?;
    assert!(native_snapshot().is_err());
    assert!(merge_native(&[original]).is_err());
    assert_eq!(std::fs::read_to_string(&path)?,"broken JSON\n");
    TEST_ROOT.with(|root| *root.borrow_mut()=None);
    Ok(())
}

#[test]
fn native_activity_copy_orders_instants_with_offsets_and_fractions() -> Result<()> {
    if !crate::memory::test_home::run("memory::activity::copy_tests::native_activity_copy_orders_instants_with_offsets_and_fractions")? { return Ok(()); }
    let target=crate::memory::memory_root().join("activity-offsets");
    TEST_ROOT.with(|root| *root.borrow_mut()=Some(target));
    let mut earlier=line("earlier","2026-12-01",1);
    earlier["ts"]=json!("2026-12-01T11:00:00+02:00");
    let plain=line("plain","2026-12-01",1);
    let mut later=line("later","2026-12-01",1);
    later["ts"]=json!("2026-12-01T10:00:00.100Z");
    merge_native(&[later.clone(),plain.clone(),earlier.clone()])?;
    assert_eq!(day("2026-12-01")?,vec![earlier.clone(),plain,later.clone()]);
    assert_eq!(overview()?["first"],earlier["ts"]);
    assert_eq!(overview()?["last"],later["ts"]);
    assert_eq!(month("2026-12")?["first"],earlier["ts"]);
    TEST_ROOT.with(|root| *root.borrow_mut()=None);
    Ok(())
}
