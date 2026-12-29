//! What is saved names who made it, and what cannot be read is named in `system.info` and is still there after the
//! next save.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use cluaiz_agents::memory::{activity, backends::config::StorageConfig, directory, store_for, NewEvent};
use home::{child, isolated, World, CHILD, OWNER};
use serde_json::{json, Value};

async fn named(w: &World) -> Result<Value> {
    Ok(w.ok(OWNER, "system.info", json!({})).await?["unreadable_records"].clone())
}

/// Files and SQLite always, Postgres and MongoDB when the variable names a server
const STORES: [(&str, &str); 4] = [("files", ""), ("sqlite", ""), ("postgres", "CLUAIZ_TEST_SAVED_POSTGRES_URL"), ("mongodb", "CLUAIZ_TEST_SAVED_MONGODB_URL")];

#[test]
fn a_chat_of_two_people_names_each_in_every_store() -> Result<()> {
    const TEST: &str = "a_chat_of_two_people_names_each_in_every_store";
    if std::env::var(CHILD).as_deref() == Ok(TEST) {
        return tokio::runtime::Runtime::new()?.block_on(async { two_people(World::new().await?).await });
    }
    for (store, variable) in STORES {
        let url = std::env::var(variable).ok();
        if !variable.is_empty() && url.is_none() { continue; }
        let home = tempfile::tempdir()?;
        let sqlite = format!("sqlite:{}", home.path().join("saved.db").to_string_lossy().replace('\\', "/"));
        let kind = if store == "mongodb" { "document" } else { "sql" };
        let storage = json!({ "stores": { "db": { "kind": kind, "url": url.unwrap_or(sqlite) } }, "default": { "primary": if store == "files" { "files" } else { "db" } } });
        let reply = child(TEST, home.path())?.env("CLUAIZ_SAVED_STORAGE", storage.to_string()).output()?;
        assert!(reply.status.success(), "{store}: {} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        println!("{store} passed");
    }
    Ok(())
}

async fn two_people(w: World) -> Result<()> {
    serde_json::from_str::<StorageConfig>(&std::env::var("CLUAIZ_SAVED_STORAGE")?)?.save()?;
    let (ann, bob) = ("u_token_ann", "u_token_bob");
    let org = format!("org_{}", uuid::Uuid::new_v4().simple());
    directory::ensure_user(ann)?;
    directory::ensure_user(bob)?;
    directory::save_org(&directory::Org { id: org.clone(), name: "Team".into(), owner: ann.into(), members: vec![directory::Member::new(bob, "member")], ..Default::default() })?;
    let chat = w.ok("ann", "sessions.create", json!({ "title": "Prices", "org_id": org, "share": "org" })).await?["id"].as_str().context("id")?.to_string();
    w.model().await?;
    let mut messages = Vec::new();
    for (who, says) in [("ann", "The price is 12"), ("bob", "The price is 14"), ("ann", "Then 13")] {
        messages.push(json!({ "role": "user", "content": says }));
        w.ask(who, json!({ "session_id": chat, "messages": messages })).await?;
        messages.push(json!({ "role": "assistant", "content": "Noted." }));
    }
    let log = store_for(&chat).read(&chat)?;
    let said: Vec<_> = log.events.iter().filter(|e| e.kind == "message" && e.data["role"] == "user").map(|e| (e.data["text"].as_str(), e.data["author"]["user"].as_str())).collect();
    assert_eq!(said, [(Some("The price is 12"), Some(ann)), (Some("The price is 14"), Some(bob)), (Some("Then 13"), Some(ann))]);
    // The chat's owner and organisation count; who asked is named when it was somebody else
    let mut lines = activity::day(&chrono::Utc::now().format("%Y-%m-%d").to_string())?;
    lines.retain(|line| line["kind"] == "model_call" && line["session"] == chat.as_str());
    lines.sort_by(|a, b| a["ts"].as_str().cmp(&b["ts"].as_str()));
    let used: Vec<_> = lines.iter().map(|line| (line["user"].as_str(), line["org"].as_str(), line["made_by"].as_str())).collect();
    let line = |made_by| (Some(ann), Some(org.as_str()), made_by);
    assert_eq!(used, [line(None), line(Some(bob)), line(None)]);
    Ok(())
}

#[test]
fn a_chat_with_a_cut_line_is_named_to_the_machines_own_user() -> Result<()> {
    isolated("a_chat_with_a_cut_line_is_named_to_the_machines_own_user", |w| async move {
        assert_eq!(named(&w).await?, json!([]));
        let chat = w.chat("ann", None).await?;
        let say = |text: &str| store_for(&chat).append(&chat, vec![NewEvent::new("message", json!({ "role": "user", "text": text, "pos": 0 }))]);
        say("The price is 12")?;
        let log = w.home.join("memory/sessions").join(&chat).join("events.jsonl");
        let whole = std::fs::read_to_string(&log)?;
        std::fs::write(&log, format!("{whole}{}", &whole[..whole.len() / 2]))?;
        let events = || w.ok("ann", "sessions.export", json!({ "session_id": chat }));
        assert!(events().await?.to_string().contains("The price is 12"));
        assert_eq!(named(&w).await?, json!([{ "kind": "session_events", "id": chat }]));
        assert!(w.ok("ann", "system.info", json!({})).await?.get("unreadable_records").is_none());
        std::fs::write(&log, whole)?;
        events().await?;
        assert_eq!(named(&w).await?, json!([]));
        Ok(())
    })
}

#[test]
fn groups_that_cannot_be_read_are_named_and_kept_when_new_ones_are_saved() -> Result<()> {
    isolated("groups_that_cannot_be_read_are_named_and_kept_when_new_ones_are_saved", |w| async move {
        let groups = json!([{ "id": "g1", "name": "Office" }]);
        w.ok(OWNER, "projects.set_groups", json!({ "groups": groups })).await?;
        let file = w.home.join("config/work_groups.json");
        let cut = &std::fs::read_to_string(&file)?[..20];
        std::fs::write(&file, cut)?;
        assert_eq!(w.ok(OWNER, "projects.groups", json!({})).await?["groups"], json!([]));
        assert_eq!(named(&w).await?, json!([{ "kind": "project_groups", "id": "u_owner" }]));
        w.ok(OWNER, "projects.set_groups", json!({ "groups": groups })).await?;
        assert_eq!(std::fs::read_to_string(file.with_extension("json.broken"))?, cut);
        assert_eq!((named(&w).await?, &w.ok(OWNER, "projects.groups", json!({})).await?["groups"]), (json!([]), &groups));
        Ok(())
    })
}

#[test]
fn settings_that_cannot_be_read_are_named_and_kept_when_one_is_changed() -> Result<()> {
    const TEST: &str = "settings_that_cannot_be_read_are_named_and_kept_when_one_is_changed";
    const OLD: &str = r#"{ "artifacts": { "keep_versions": 7, "of_another_version": 1 } }"#;
    if std::env::var(CHILD).as_deref() == Ok(TEST) {
        return tokio::runtime::Runtime::new()?.block_on(async {
            let w = World::new().await?;
            assert_eq!(named(&w).await?, json!([{ "kind": "settings", "id": "settings.json" }]));
            let file = w.home.join("config/settings.json");
            assert_eq!(std::fs::read_to_string(&file)?, OLD);
            w.ok(OWNER, "config.set", json!({ "section": "artifacts", "patch": { "keep_versions": 9 } })).await?;
            assert_eq!(std::fs::read_to_string(w.home.join("config/settings.json.broken")).context("kept")?, OLD);
            assert!(std::fs::read_to_string(&file)?.contains("\"keep_versions\": 9"));
            assert_eq!(named(&w).await?, json!([]));
            Ok(())
        });
    }
    let home = tempfile::tempdir()?;
    std::fs::create_dir_all(home.path().join("config"))?;
    std::fs::write(home.path().join("config/settings.json"), OLD)?;
    let reply = child(TEST, home.path())?.output()?;
    assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
    Ok(())
}

/// The broken file is taken away while the Engine runs: a setting can still be saved
#[test]
fn settings_can_be_saved_after_the_broken_file_was_deleted() -> Result<()> {
    const TEST: &str = "settings_can_be_saved_after_the_broken_file_was_deleted";
    if std::env::var(CHILD).as_deref() == Ok(TEST) {
        return tokio::runtime::Runtime::new()?.block_on(async {
            let w = World::new().await?;
            assert_eq!(named(&w).await?, json!([{ "kind": "settings", "id": "settings.json" }]));
            let file = w.home.join("config/settings.json");
            std::fs::remove_file(&file)?;
            w.ok(OWNER, "config.set", json!({ "section": "artifacts", "patch": { "keep_versions": 11 } })).await?;
            assert!(std::fs::read_to_string(&file)?.contains("\"keep_versions\": 11"));
            assert_eq!(named(&w).await?, json!([]));
            Ok(())
        });
    }
    let home = tempfile::tempdir()?;
    std::fs::create_dir_all(home.path().join("config"))?;
    std::fs::write(home.path().join("config/settings.json"), "{ cut")?;
    let reply = child(TEST, home.path())?.output()?;
    assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
    Ok(())
}
