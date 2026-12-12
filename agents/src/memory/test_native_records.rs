use super::*;
use anyhow::{Context, Result};
use crate::memory::{backends::{config, config::StorageConfig, records}, notes::NoteStore};
use serde_json::json;

#[test]
fn test_native_files_skip_duplicate_records_and_keep_replicas() -> Result<()> {
    if !crate::memory::test_home::run("memory::agents::native_tests::test_native_files_skip_duplicate_records_and_keep_replicas")? { return Ok(()); }
    let root=crate::memory::memory_root();
    let notes=NoteStore::shared();
    let first=notes.add("First","global",None,"confirmed",false,"user",vec![],0)?;
    assert_eq!(first.id,"n:1");
    assert!(records::list("note")?.is_empty() && records::list("note_sequence")?.is_empty());
    notes.forget(&first.id,"confirmed","user",0)?;
    assert_eq!(notes.add("Second","global",None,"confirmed",false,"user",vec![],0)?.id,"n:2");
    let def=AgentDef{name:"worker".into(),instructions:"Native definition".into(),..Default::default()};
    save("s_native","worker",&def)?;
    assert_eq!(get("s_native","worker")?,Some(def.clone()));
    assert!(records::list("agent")?.is_empty());
    let long_name="a".repeat(64);let mut parent="s_long".to_string();
    for _ in 0..4 {
        save(&parent,&long_name,&AgentDef{name:long_name.clone(),instructions:"Long native path".into(),..Default::default()})?;
        parent=agent_session(&parent,&long_name);
    }
    assert!(parent.len()>255);delete_tree("s_long")?;
    let url=format!("sqlite:{}",root.join("replica.db").to_string_lossy().replace('\\',"/"));
    let settings:StorageConfig=serde_json::from_value(json!({"stores":{"replica":{"kind":"sql","url":url}},"default":{"primary":"files","replicas":["replica"]}}))?;
    settings.save()?;
    let third=notes.add("Third","global",None,"confirmed",false,"user",vec![],0)?;
    assert_eq!(third.id,"n:3");
    save("s_native","worker",&def)?;
    config::record_store("replica")?.records("note")?;
    let replica=config::named_store("replica")?;
    assert!(replica.record("note","n:3")?.is_some());
    assert!(replica.record("note_sequence","highest")?.context("replica sequence")?.contains('3'));
    assert!(replica.record("agent","s_native/agents/worker")?.is_some());
    for kind in ["note","note_sequence","agent"] { assert!(config::named_store("files")?.records(kind)?.is_empty()); }
    notes.update("n:3",None,Some(true),0)?;
    config::record_store("replica")?.records("note")?;
    assert!(replica.record("note","n:3")?.context("edited replica")?.contains("true"));
    let blocked=root.join("blocked-store");std::fs::write(&blocked,"not a folder")?;
    let broken:StorageConfig=serde_json::from_value(json!({"stores":{"broken":{"kind":"files","url":blocked}},"default":{"primary":"files","replicas":["broken"]}}))?;
    broken.save()?;
    assert!(notes.add("Not yet committed","global",None,"confirmed",false,"user",vec![],0).is_err());
    assert!(!notes.all()?.iter().any(|note|note.text=="Not yet committed"));
    assert!(notes.forget("n:3","confirmed","user",0).is_err());
    assert!(notes.all()?.iter().any(|note|note.id=="n:3"));
    let long_path=std::iter::repeat_n(long_name.clone(),4).collect::<Vec<_>>().join("/");
    let target=folder(&agent_session("s_rejected",&long_path));
    assert!(save("s_rejected",&long_path,&AgentDef{name:long_name,instructions:"Rejected before write".into(),..Default::default()}).is_err());
    assert!(!target.join("AGENT.md").exists());
    settings.save()?;
    let recovered=notes.add("Recovered write","global",None,"confirmed",false,"user",vec![],0)?;
    config::record_store("replica")?.records("note")?;
    assert!(config::named_store("replica")?.record("note",&recovered.id)?.is_some());
    notes.forget("n:3","confirmed","user",0)?;
    delete_tree("s_native/agents/worker")?;
    config::record_store("replica")?.records("note")?;
    assert!(replica.record("note","n:3")?.is_none());
    assert!(replica.record("agent","s_native/agents/worker")?.is_none());
    Ok(())
}
