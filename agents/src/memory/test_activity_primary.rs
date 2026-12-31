use super::*;
use crate::memory::backends::{config, config::StorageConfig, records};

#[test]
fn test_activity_primary_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_ACTIVITY_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-activity-primary-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [("write", "a"), ("read", "b"), ("deleted", "a")] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::activity::primary_tests::test_activity_primary_across_two_homes", "--exact", "--nocapture"])
                .env("CLUAIZ_HOME", root.join(home)).env("CLUAIZ_ACTIVITY_PHASE", phase).env("CLUAIZ_ACTIVITY_DB_ROOT", &root).output()?;
            assert!(output.status.success(), "{phase}: {} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let shared = PathBuf::from(std::env::var("CLUAIZ_ACTIVITY_DB_ROOT")?);
    let url = format!("sqlite://{}", shared.join("shared.db").to_string_lossy().replace('\\', "/"));
    let settings: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url}},"default":{"primary":"db"}}))?;
    settings.save()?;
    let date = chrono::NaiveDate::from_ymd_opt(2026,12,8).context("test date")?;
    match phase.as_deref() {
        Some("write") => {
            write(json!({"id":"a","ts":"2026-12-08T09:00:00Z","kind":"model_call","org":"org_a","user":"u_a","model":"test","input_tokens":7,"output_tokens":3}))?;
            write(json!({"id":"b","ts":"2026-12-08T10:00:00Z","kind":"model_call","org":"org_b","user":"u_b","model":"test","input_tokens":11}))?;
            write(json!({"id":"c","ts":"2027-01-01T09:00:00Z","kind":"command","command":"git commit"}))?;
        }
        Some("read") => {
            assert!(!root().join("2026-12/2026-12-08.jsonl").exists());
            assert_eq!(day("2026-12-08")?.iter().map(|line| line["id"].as_str()).collect::<Vec<_>>(), [Some("a"),Some("b")]);
            assert_eq!(month("2026-12")?["actions"],2);
            assert_eq!(overview()?["actions"],3);
            let rows = usage(date,date,Some("org_a"),Some("u_a"))?;
            assert_eq!(rows.len(),1); assert_eq!(rows[0]["input_tokens"],7);
            assert!(usage(date,date,Some("org_b"),Some("u_a"))?.is_empty());
            let new_year = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).context("test date")?;
            let range = usage(date, new_year, None, None)?;
            assert_eq!(range.iter().map(|row| row["input_tokens"].as_u64()).collect::<Vec<_>>(), [Some(7), Some(11)]);
            assert!(usage(new_year, date, None, None)?.is_empty());
            assert_eq!(rebuild()?,3);
            let before = overview()?; assert_eq!(rebuild()?,3); assert_eq!(overview()?,before);
            records::put("activity","a","org_a",&json!({"id":"a","ts":"2026-12-08T09:00:00Z","kind":"model_call","org":"org_a","user":"u_a","model":"test","input_tokens":20}).to_string())?;
            assert_eq!(overview()?["input_tokens"],31);
            records::delete("activity","b")?;
            let whole = || -> Result<_> { Ok((day("2026-12-08")?.len(), overview()?, rebuild()?, usage(date,date,None,None)?)) };
            let before = whole()?; assert!(before.0 > 0);
            records::put("activity","bad","org_a","invalid JSON")?;
            // One line that cannot be read is left out and named; the others are still counted
            let named = |id: &str| crate::memory::unreadable::list().iter().any(|r| r.kind == "activity" && r.id == id);
            assert_eq!(whole()?, before); assert!(named("bad"));
            records::delete("activity","bad")?;
            records::put("activity","bad","org_a",&json!({"id":"bad","ts":"../../escape"}).to_string())?;
            assert_eq!(whole()?, before); assert!(named("bad"));
            assert!(!root().parent().context("activity parent")?.join("escape").exists());
            records::delete("activity","bad")?;
        }
        Some("deleted") => {
            assert_eq!(day("2026-12-08")?.len(),1);
            assert_eq!(overview()?["actions"],2);
            let down: StorageConfig=serde_json::from_value(json!({"stores":{"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},"default":{"primary":"offline"}}))?;
            down.save()?;
            assert!(day("2026-12-08").is_err() && month("2026-12").is_err() && overview().is_err());
            assert!(usage(date,date,None,None).is_err() && rebuild().is_err());
            return Ok(());
        }
        _ => anyhow::bail!("Unknown test phase"),
    }
    config::record_store("db")?.records("activity")?;
    Ok(())
}

#[test]
fn sessionless_activity_copies_in_both_directions() -> Result<()> {
    if !crate::memory::test_home::run("memory::activity::primary_tests::sessionless_activity_copies_in_both_directions")? { return Ok(()); }
    let db = crate::memory::memory_root().join("activity-copy.db");
    std::fs::create_dir_all(crate::memory::memory_root())?;
    let settings: StorageConfig = serde_json::from_value(json!({
        "stores":{"db":{"kind":"sql","url":format!("sqlite:{}",db.to_string_lossy().replace('\\',"/"))}},
        "default":{"primary":"files"}
    }))?;
    settings.save()?;
    write(json!({"id":"chat","kind":"model_call","ts":"2026-12-12T12:00:00Z"}))?;
    let path = root().join("2026-12/2026-12-12.jsonl");
    let fresh: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    assert_eq!(fresh["user"], "u_owner");
    assert_eq!(fresh["org"], "org_u_owner");
    writeln!(std::fs::OpenOptions::new().append(true).open(&path)?, "{}", json!({"id":"old","kind":"model_call","ts":"2026-12-12T11:00:00Z"}))?;
    let copied = crate::memory::backends::copy_records::copy_records("files","db")?;
    assert_eq!(copied["copied"]["activity"], 2);
    let restored = crate::memory::backends::copy_records::copy_records("db","files")?;
    assert_eq!(restored["copied"]["activity"], 2);
    let lines = day("2026-12-12")?;
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|line| line["org"] == "org_u_owner" && line["user"] == "u_owner"));
    Ok(())
}
