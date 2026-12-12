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
        std::fs::remove_dir_all(root)?;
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
            assert_eq!(rebuild()?,3);
            let before = overview()?; assert_eq!(rebuild()?,3); assert_eq!(overview()?,before);
            records::put("activity","a","org_a",&json!({"id":"a","ts":"2026-12-08T09:00:00Z","kind":"model_call","org":"org_a","user":"u_a","model":"test","input_tokens":20}).to_string())?;
            assert_eq!(overview()?["input_tokens"],31);
            records::delete("activity","b")?;
            records::put("activity","bad","org_a","invalid JSON")?;
            assert!(day("2026-12-08").is_err() && month("2026-12").is_err() && overview().is_err());
            assert!(usage(date,date,None,None).is_err() && rebuild().is_err());
            records::delete("activity","bad")?;
            records::put("activity","bad","org_a",&json!({"id":"bad","ts":"../../escape"}).to_string())?;
            assert!(overview().is_err() && rebuild().is_err());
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
