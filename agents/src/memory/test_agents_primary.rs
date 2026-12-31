use super::*;
use crate::memory::{backends::{config, config::StorageConfig, records}, HeaderChange};
use serde_json::json;

#[test]
fn test_agent_definitions_across_two_homes() -> Result<()> {
    let phase=std::env::var("CLUAIZ_AGENTS_PHASE").ok();
    if phase.is_none() {
        let root=std::env::temp_dir().join(format!("cluaiz-agents-primary-{}",uuid::Uuid::new_v4().simple()));std::fs::create_dir_all(&root)?;
        for (phase,home) in [("create","a"),("edit","b"),("delete","a"),("negative","b")] {
            let output=std::process::Command::new(std::env::current_exe()?).args(["memory::agents::primary_tests::test_agent_definitions_across_two_homes","--exact","--nocapture"])
                .env("CLUAIZ_HOME",root.join(home)).env("CLUAIZ_AGENTS_PHASE",phase).env("CLUAIZ_AGENTS_DB_ROOT",&root).output()?;
            assert!(output.status.success(),"{phase}: {} {}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;return Ok(());
    }
    let root=PathBuf::from(std::env::var("CLUAIZ_AGENTS_DB_ROOT")?);
    let url=|name:&str|format!("sqlite:{}",root.join(name).to_string_lossy().replace('\\',"/"));
    let settings:StorageConfig=serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url("primary.db")},"other":{"kind":"sql","url":url("other.db")},"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},"default":{"primary":"db"},"sessions":{"s_override":{"primary":"other"},"s_unrelated":{"primary":"offline"}}}))?;
    settings.save()?;
    let def=|name:&str|AgentDef{name:name.into(),description:"Research assistant".into(),role:Some("reviewer".into()),model:Some("provider/model".into()),tools:Some(json!(["test_tool"])),skills:vec!["review".into()],agents:vec!["child".into()],instructions:"Preserve these instructions".into()};
    match phase.as_deref() {
        Some("create")=>{
            for (session,store,org) in [("s_parent","db","org_a"),("s_peer","db","org_b"),("s_override","other","org_a")] {
                config::named_store(store)?.set_header(session,HeaderChange{owner:Some(Some("u_a".into())),org_id:Some(Some(org.into())),..Default::default()})?;
            }
            save("s_parent","worker",&def("worker"))?;
            save("s_parent","worker/child",&def("child"))?;
            save("s_peer","worker",&def("worker"))?;
            save("s_override","worker",&def("worker"))?;
            records::put("agent","s_parent/agents/foreign","org_b",&render(&def("foreign")))?;
        }
        Some("edit")=>{
            assert!(!folder("s_parent/agents/worker").join("AGENT.md").exists());
            assert_eq!(get("s_parent","worker")?,Some(def("worker")));
            assert_eq!(get("s_parent","worker/child")?,get("s_parent/agents/worker","child")?);
            assert_eq!(list("s_parent")?.iter().map(|d|d.name.as_str()).collect::<Vec<_>>(),["worker"]);
            assert_eq!(list("s_parent/agents/worker")?.iter().map(|d|d.name.as_str()).collect::<Vec<_>>(),["child"]);
            assert!(get("s_parent","foreign")?.is_none() && get("s_parent","missing")?.is_none());
            assert!(get("s_parent","../escape").is_err());
            assert!(save("s_parent","worker",&def("mismatch")).is_err());
            let mut edited=def("worker");edited.instructions="Edited in home B".into();save("s_parent","worker",&edited)?;
            records::put("agent","s_parent/agents/bad","org_a","invalid YAML")?;
            assert!(get("s_parent","bad").is_err() && !list("s_parent")?.is_empty() && list("s_parent")?.iter().all(|d| d.name != "bad" && d.name != "mismatch"));records::delete("agent","s_parent/agents/bad")?;
            records::put("agent","s_parent/agents/bad","org_a",&render(&def("mismatch")))?;
            assert!(get("s_parent","bad").is_err() && !list("s_parent")?.is_empty() && list("s_parent")?.iter().all(|d| d.name != "bad" && d.name != "mismatch"));records::delete("agent","s_parent/agents/bad")?;
            assert!(config::named_store("db")?.record("agent","s_override/agents/worker")?.is_none());
            assert!(get("s_override","worker")?.is_some());
        }
        Some("delete")=>{
            assert_eq!(get("s_parent","worker")?.context("edited definition")?.instructions,"Edited in home B");
            delete_tree("s_parent/agents/worker")?;
            assert!(get("s_parent","worker")?.is_none() && get("s_parent","worker/child")?.is_none());
            assert!(list("s_parent")?.is_empty());
            assert!(get("s_peer","worker")?.is_some());
            delete_tree("s_override")?;
            assert!(get("s_override","worker")?.is_none());
        }
        Some("negative")=>{
            let local=folder("s_parent/agents/worker");std::fs::create_dir_all(&local)?;std::fs::write(local.join("AGENT.md"),render(&def("worker")))?;
            assert!(get("s_parent","worker")?.is_none());
            let down:StorageConfig=serde_json::from_value(json!({"stores":{"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},"default":{"primary":"offline"}}))?;down.save()?;
            assert!(get("s_parent","worker").is_err() && list("s_parent").is_err());
            assert!(save("s_parent","worker",&def("worker")).is_err() && delete_tree("s_parent").is_err());
            return Ok(());
        }
        _=>anyhow::bail!("Unknown test phase"),
    }
    config::record_store("db")?.records("agent")?;config::record_store("other")?.records("agent")?;
    Ok(())
}
