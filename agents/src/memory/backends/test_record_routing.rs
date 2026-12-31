use super::*;

#[test]
fn test_record_routing_files_sqlite_replicas_scopes() -> Result<()> {
    if std::env::var_os("CLUAIZ_RECORD_TEST_CHILD").is_none() {
        let home = std::env::temp_dir().join(format!("cluaiz-record-routing-{}", uuid::Uuid::new_v4().simple()));
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["memory::backends::records::tests::test_record_routing_files_sqlite_replicas_scopes", "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", &home).env("CLUAIZ_RECORD_TEST_CHILD", "1").output()?;
        assert!(output.status.success(), "{} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        crate::memory::test_home::remove_folder(home)?;
        return Ok(());
    }
    put("note", "../n", "a", "first")?;
    assert_eq!(get("note", "../n")?.as_deref(), Some("first"));
    put("note", "../n", "a", "edited")?;
    assert_eq!(list("note")?, vec!["edited"]);
    assert!(get_for_org("note", "../n", "b")?.is_none());
    assert!(list_for_org("note", "b")?.is_empty());
    delete("note", "../n")?;
    delete("note", "../n")?;
    assert!(get("note", "../n")?.is_none());
    assert!(put("../bad", "x", "a", "bad").is_err());
    assert!(delete("note", "").is_err());
    let root = cluaiz_core::EnvironmentManager::current().global_dir.clone();
    let url = |name: &str| format!("sqlite://{}", root.join(name).to_string_lossy().replace('\\', "/"));
    let config: StorageConfig = serde_json::from_value(serde_json::json!({
        "stores": {"db": {"kind":"sql","url":url("primary.db")}, "replica": {"kind":"sql","url":url("replica.db")}, "offline": {"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},
        "default": {"primary":"db","replicas":["replica"]},
        "projects": {"p": {"primary":"files"}, "private": {"primary":"offline","never_remote":true}},
        "sessions": {"unrelated": {"primary":"offline"}, "s_agent": {"primary":"replica"}}
    }))?;
    config.save()?;
    put("note", "n", "a", "database")?;
    put("note", "other", "b", "private")?;
    assert_eq!(get("note", "n")?.as_deref(), Some("database"));
    assert_eq!(list_for_org("note", "a")?, vec!["database"]);
    let replica = config::record_store("replica")?;
    assert!(replica.record("note", "n")?.is_some());
    let writers: Vec<_> = (0..4).map(|writer| std::thread::spawn(move || -> Result<()> {
        for version in 0..8 {
            put("note", "race", "a", &format!("{writer}/{version}"))?;
            if version % 3 == 0 { delete("note", "race")?; }
        }
        Ok(())
    })).collect();
    for writer in writers { writer.join().map_err(|_| anyhow::anyhow!("record writer panicked"))??; }
    let primary = get("note", "race")?;
    let mirrored = replica.record("note", "race")?.map(|body| serde_json::from_str::<Record>(&body).map(|record| record.body)).transpose()?;
    assert_eq!(primary, mirrored);
    put("project_memory", "p/fact", "a", "project files")?;
    assert_eq!(get("project_memory", "p/fact")?.as_deref(), Some("project files"));
    assert!(config::record_store("files")?.record("project_memory", "p/fact")?.is_some());
    put("project_memory", "private/fact", "a", "private files")?;
    let stale = serde_json::to_string(&Record { id: "p/fact".into(), org_id: "a".into(), body: "stale old primary".into(), native: None })?;
    config::record_store("db")?.put_record("project_memory", "p/fact", "a", &stale)?;
    assert_eq!(list("project_memory")?, vec!["project files", "private files"]);
    put("agent", "s_agent/worker", "a", "agent on session store")?;
    assert_eq!(get("agent", "s_agent/worker")?.as_deref(), Some("agent on session store"));
    assert!(config::record_store("db")?.record("agent", "s_agent/worker")?.is_none());
    config::record_store("db")?.put_record("note", "malformed", "a", "not an envelope")?;
    assert!(get("note", "malformed").is_err());
    assert!(!list("note")?.is_empty(), "the others are listed");
    assert!(crate::memory::unreadable::list().iter().any(|r| r.kind == "note"));
    assert!(config::record_store("db")?.record("note", "malformed")?.is_some(), "it stays as it is");
    config::record_store("db")?.delete_record("note", "malformed")?;
    delete("note", "n")?;
    assert!(get("note", "n")?.is_none());
    assert!(replica.record("note", "n")?.is_none());
    Ok(())
}
