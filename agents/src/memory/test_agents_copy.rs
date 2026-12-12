use super::*;
use super::super::{HeaderChange, backends::config::{self, StorageConfig}};
use serde_json::json;

fn header(id: &str) -> Result<()> {
    JsonlStore::shared().set_header(id, HeaderChange {owner:Some(Some("u_owner".into())),org_id:Some(Some("org_copy".into())),..Default::default()})?;
    Ok(())
}

fn definition(name: &str) -> String {
    format!("---\nname: {name}\nfuture: preserve\n---\nLiteral --- instructions\n")
}

#[test]
fn native_agent_copy_combines_headers_and_nested_files_without_database_reads() -> Result<()> {
    if !super::super::test_home::run("memory::agents::copy_tests::native_agent_copy_combines_headers_and_nested_files_without_database_reads")? { return Ok(()); }
    for id in ["chat_main","my chat"] { header(id)?; }
    let ids = ["chat_main/agents/worker","chat_main/agents/worker/agents/child","chat_main/runs/run_a/agents/helper","my chat/agents/worker"];
    for id in ids {
        let body=definition(id.rsplit('/').next().context("agent name")?);
        write_native(id,&body)?;
    }
    header(ids[3])?; // Public agents.set writes this header even before the first run.
    assert!(JsonlStore::shared().header(ids[0])?.is_none());
    assert!(JsonlStore::shared().header(ids[1])?.is_none());
    assert!(JsonlStore::shared().header("chat_main/runs/run_a")?.is_none());
    let before=native_records()?;
    assert_eq!(before.len(),4);
    for (id,org,body) in &before {
        assert!(ids.contains(&id.as_str()));
        assert_eq!(org,"org_copy");
        assert_eq!(*body,definition(id.rsplit('/').next().context("name")?));
    }
    let root=super::super::memory_root();
    let settings:StorageConfig=serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":format!("sqlite:{}",root.join("agent-copy.db").to_string_lossy().replace('\\',"/"))}},"default":{"primary":"db"}}))?;
    settings.save()?;
    assert_eq!(native_records()?,before);
    for (id,_,_) in &before { std::fs::remove_file(folder(id).join("AGENT.md"))?; }
    assert!(native_records()?.is_empty());
    for (id,org,body) in &before { merge_native(id,org,body)?; }
    assert_eq!(native_records()?,before);
    for (id,org,body) in &before { merge_native(id,org,body)?; }
    assert_eq!(native_records()?,before);
    assert!(config::named_store("db")?.records("agent")?.is_empty());
    Ok(())
}

#[test]
fn native_agent_copy_reports_unrecoverable_ids_and_rejects_foreign_metadata() -> Result<()> {
    if !super::super::test_home::run("memory::agents::copy_tests::native_agent_copy_reports_unrecoverable_ids_and_rejects_foreign_metadata")? { return Ok(()); }
    header("my chat")?;
    let id="my chat/agents/worker";
    let body=definition("worker");
    write_native(id,&body)?;
    let error=native_records().expect_err("unheaded hashed definition must not disappear");
    assert!(error.to_string().contains("no recoverable session id"));
    header(id)?;
    assert_eq!(native_records()?,vec![(id.into(),"org_copy".into(),body.clone())]);
    assert!(merge_native(id,"org_other",&body).is_err());
    assert!(merge_native(id,"org_copy",&definition("wrong")).is_err());
    assert_eq!(std::fs::read_to_string(folder(id).join("AGENT.md"))?,body);
    assert!(merge_native("missing/agents/worker","org_copy",&body).is_err());
    assert!(!folder("missing/agents/worker").join("AGENT.md").exists());
    std::fs::write(folder(id).join("AGENT.md"),"invalid front matter")?;
    assert!(native_records().is_err());
    Ok(())
}
