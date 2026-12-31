use super::*;
use anyhow::{Context, Result};
use super::super::backends::{config, config::StorageConfig};
use serde_json::json;

fn execute_sql(url: &str, statement: &'static str) -> Result<()> {
    use sqlx::Connection;
    tokio::runtime::Runtime::new()?.block_on(async {
        let mut connection = sqlx::SqliteConnection::connect(url).await?;
        sqlx::query(statement).execute(&mut connection).await?;
        connection.close().await?;
        Ok(())
    })
}

#[test]
fn test_interrupted_replacement_keeps_a_live_note() -> Result<()> {
    if !super::super::test_home::run("memory::notes::primary_tests::test_interrupted_replacement_keeps_a_live_note")? { return Ok(()); }
    let root = super::super::memory_root();
    std::fs::create_dir_all(&root)?;
    let url = format!("sqlite:{}",root.join("interrupted.db").to_string_lossy().replace('\\',"/"));
    let settings:StorageConfig=serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url,"down_for_seconds":1}},"default":{"primary":"db"}}))?;
    settings.save()?;
    let notes=NoteStore::shared();
    let first=notes.add("First","global",None,"confirmed",false,"user",vec![],30)?;
    notes.all()?;
    execute_sql(&url,"CREATE TRIGGER block_note BEFORE INSERT ON cluaiz_records WHEN NEW.kind='note' AND NEW.id='n:2' BEGIN SELECT RAISE(FAIL, 'injected replacement failure'); END")?;
    notes.replace(&first.id,"Second","confirmed","user",vec![],30)?.context("replace")?;
    assert!(notes.all().is_err());
    let raw=config::named_store("db")?.records("note")?;
    let stored:Vec<Note>=raw.iter().map(|body| {let value:serde_json::Value=serde_json::from_str(body)?;Ok(serde_json::from_str(value["body"].as_str().context("record body")?)?)}).collect::<Result<_>>()?;
    assert!(stored.iter().any(|note|note.id==first.id&&note.is_live()));
    println!("Interrupted replacement: original live note retained");
    execute_sql(&url,"DROP TRIGGER block_note")?;
    config::reset();
    assert_eq!(notes.all()?.iter().filter(|note|note.is_live()).map(|note|note.id.as_str()).collect::<Vec<_>>(),["n:2"]);
    let proposal=notes.replace("n:2","Third","proposed","model",vec![],30)?.context("proposal")?;
    notes.all()?;
    execute_sql(&url,"CREATE TRIGGER block_note BEFORE INSERT ON cluaiz_records WHEN NEW.kind='note' AND NEW.id='n:3' AND instr(NEW.body,'confirmed')>0 BEGIN SELECT RAISE(FAIL, 'injected confirmation failure'); END")?;
    notes.update(&proposal.note.id,Some("confirmed"),None,30)?.context("confirmation")?;
    assert!(notes.all().is_err());
    let raw=config::named_store("db")?.record("note","n:2")?.context("original")?;
    let envelope:serde_json::Value=serde_json::from_str(&raw)?;
    let original:Note=serde_json::from_str(envelope["body"].as_str().context("body")?)?;
    assert!(original.is_live());
    println!("Interrupted confirmation: original live note retained");
    execute_sql(&url,"DROP TRIGGER block_note")?;
    config::reset();
    assert_eq!(notes.all()?.iter().filter(|note|note.is_live()).map(|note|note.id.as_str()).collect::<Vec<_>>(),["n:3"]);
    Ok(())
}

#[test]
fn test_notes_primary_across_two_homes() -> Result<()> {
    let phase = std::env::var("CLUAIZ_NOTES_PHASE").ok();
    if phase.is_none() {
        let root = std::env::temp_dir().join(format!("cluaiz-notes-primary-{}",uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root)?;
        for (phase, home) in [("create","a"),("edit","b"),("delete","a"),("empty_sequence","b"),("negative","a")] {
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::notes::primary_tests::test_notes_primary_across_two_homes","--exact","--nocapture"])
                .env("CLUAIZ_HOME",root.join(home)).env("CLUAIZ_NOTES_PHASE",phase).env("CLUAIZ_NOTES_DB_ROOT",&root).output()?;
            assert!(output.status.success(),"{phase}: {} {}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
        }
        crate::memory::test_home::remove_folder(root)?;
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("CLUAIZ_NOTES_DB_ROOT")?);
    let url = |name: &str| format!("sqlite://{}",root.join(name).to_string_lossy().replace('\\',"/"));
    let config: StorageConfig = serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":url("primary.db")},"replica":{"kind":"sql","url":url("replica.db")}},"default":{"primary":"db","replicas":["replica"]}}))?;
    config.save()?;
    let notes = NoteStore::shared();
    match phase.as_deref() {
        Some("create") => {
            let extra = |user: &str| Extra {user:Some(user.into()),kind:Some("preference".into())};
            assert_eq!(notes.add_with("Likes tea","workspace",Some("project"),"confirmed",true,"user",vec![],extra("alice"),0)?.id,"n:1");
            assert_eq!(notes.add_with("Likes coffee","global",None,"confirmed",false,"user",vec![],extra("bob"),0)?.id,"n:2");
            let proposed = notes.replace("n:1","Likes green tea","proposed","model",vec![],30)?.context("replacement")?;
            assert_eq!(proposed.note.id,"n:3"); assert!(proposed.superseded.is_none());
        }
        Some("edit") => {
            assert!(!notes.path.exists());
            let all=notes.all()?;assert_eq!(all.iter().map(|n|n.id.as_str()).collect::<Vec<_>>(),["n:1","n:2","n:3"]);
            assert_eq!(all.iter().filter(|n|n.is_live()&&n.belongs_to(Some("alice"))).count(),1);
            assert!(!all[0].belongs_to(Some("bob")) && all[0].applies_to(None,Some("project")));
            let change=notes.update("n:3",Some("confirmed"),None,30)?.context("confirm")?;
            assert_eq!(change.superseded.context("old note")?.id,"n:1");
            assert!(change.note.pinned && change.note.user.as_deref()==Some("alice"));
            notes.forget("n:2","confirmed","user",0)?.context("forget")?;
            notes.update("n:3",None,Some(false),0)?.context("unpin")?;
            assert_eq!(notes.all()?.len(),1);
        }
        Some("delete") => {
            let current=notes.all()?;assert_eq!(current.len(),1);assert_eq!(current[0].text,"Likes green tea");assert!(!current[0].pinned);
            let proposal=notes.forget("n:3","proposed","model",0)?.context("forget proposal")?;
            assert_eq!(proposal.note.id,"n:4");
            notes.update("n:4",Some("confirmed"),None,0)?.context("confirm forget")?;
            assert!(notes.all()?.is_empty());
        }
        Some("empty_sequence") => {
            assert!(notes.all()?.is_empty());
            let fact=notes.propose_for_fact("Project fact","workspace",Some("project"),"fact:test",false,None,vec![],Extra::default(),0)?;
            assert_eq!(fact.id,"n:5");
            notes.mark_moved(&fact.id,"project/.agents/memory/test.md",30)?.context("move")?;
            assert_eq!(notes.all()?[0].status,"moved");
            let next=notes.add("Next","global",None,"confirmed",false,"user",vec![],0)?;
            assert_eq!(next.id,"n:6"); assert_eq!(notes.all()?.len(),1);
            assert!(notes.forget("n:99","confirmed","user",0)?.is_none());
            assert!(notes.update("n:99",Some("confirmed"),None,0)?.is_none());
        }
        Some("negative") => {
            assert_eq!(notes.all()?[0].id,"n:6");
            records::put("note","bad","org_u_owner","not JSON")?;
            assert_eq!(notes.all()?.iter().map(|n|n.id.as_str()).collect::<Vec<_>>(),["n:6"],"the others are listed");
            for pinned in [true,false] { assert_eq!(notes.update("n:6",None,Some(pinned),0)?.context("note")?.note.pinned,pinned); }
            assert_eq!(records::get("note","bad")?.as_deref(),Some("not JSON"),"it stays as it is");
            records::delete("note","bad")?;
            records::put("note_sequence","highest","org_u_owner","bad sequence")?;
            assert!(notes.add("X","global",None,"confirmed",false,"user",vec![],0).is_err());
            records::put("note_sequence","highest","org_u_owner",&u64::MAX.to_string())?;
            assert!(notes.add("X","global",None,"confirmed",false,"user",vec![],0).is_err());
            records::put("note_sequence","highest","org_u_owner","6")?;
        }
        _ => anyhow::bail!("Unknown test phase"),
    }
    config::record_store("db")?.records("note")?;
    config::record_store("replica")?.records("note")?;
    assert_eq!(config::named_store("db")?.records("note")?,config::named_store("replica")?.records("note")?);
    if phase.as_deref()==Some("negative") {
        let down:StorageConfig=serde_json::from_value(json!({"stores":{"offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},"default":{"primary":"offline"}}))?;
        down.save()?;
        assert!(notes.all().is_err());
        assert!(notes.add("X","global",None,"confirmed",false,"user",vec![],0).is_err());
        assert!(notes.forget("n:6","confirmed","user",0).is_err());
        assert!(notes.update("n:6",Some("confirmed"),None,0).is_err());
    }
    Ok(())
}
