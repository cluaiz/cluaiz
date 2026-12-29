//! Saved records in every kind of store: files and SQLite always, Postgres and MongoDB when
//! `CLUAIZ_TEST_SAVED_POSTGRES_URL` / `CLUAIZ_TEST_SAVED_MONGODB_URL` name a server. Each test runs in an Engine
//! home of its own; ids carry a random part, so a database may be used again.
use super::backends::{block, config::{self, StorageConfig}, document::DocumentBackend, sql::SqlBackend, Generic};
use super::directory::{self, Member, Org};
use super::notes::NoteStore;
use super::{store_for, EventStore, HeaderChange, NewEvent, SessionHeader};
use crate::workspace::projects::Projects;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

const STORES: [(&str, &str); 4] = [("files", ""), ("sqlite", ""), ("postgres", "CLUAIZ_TEST_SAVED_POSTGRES_URL"), ("mongodb", "CLUAIZ_TEST_SAVED_MONGODB_URL")];

/// Runs `check` once for each store, each time as a process with an empty home
fn in_every_store(test: &str, check: impl FnOnce(&Data) -> Result<()>) -> Result<()> {
    if let Ok(store) = std::env::var("CLUAIZ_SAVED_STORE") {
        return check(&Data::make(&store)?);
    }
    for (store, variable) in STORES {
        let url = std::env::var(variable).ok();
        if !variable.is_empty() && url.is_none() { continue; }
        let home = std::env::temp_dir().join(format!("cluaiz-saved-{}", uuid::Uuid::new_v4().simple()));
        let child = std::process::Command::new(std::env::current_exe()?).args([&format!("memory::saved_data::{test}"), "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", &home).env("CLUAIZ_SAVED_STORE", store).env("CLUAIZ_SAVED_URL", url.unwrap_or_default()).output()?;
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && out.contains("1 passed"), "{store}: {out}\n{}", String::from_utf8_lossy(&child.stderr));
        let _ = std::fs::remove_dir_all(home);
        eprintln!("{test}: {store} passed");
    }
    Ok(())
}

/// One of every kind that has a record of its own
struct Data {
    store: String,
    url: String,
    user: String,
    org: String,
    project: String,
    note: String,
    chat: String,
}

const KINDS: [&str; 5] = ["user", "org", "project", "note", "session"];

impl Data {
    fn make(store: &str) -> Result<Self> {
        let mut url = std::env::var("CLUAIZ_SAVED_URL").unwrap_or_default();
        if store != "files" {
            if store == "sqlite" { url = format!("sqlite:{}", super::memory_root().join("saved.db").to_string_lossy().replace('\\', "/")); }
            std::fs::create_dir_all(super::memory_root())?;
            let kind = if store == "mongodb" { "document" } else { "sql" };
            let settings: StorageConfig = serde_json::from_value(json!({ "stores": { "db": { "kind": kind, "url": url } }, "default": { "primary": "db" } }))?;
            settings.save()?;
        }
        let part: String = uuid::Uuid::new_v4().simple().to_string().chars().take(8).collect();
        let user = format!("u_token_{part}");
        directory::ensure_user(&user)?;
        let mut org = Org { id: format!("org_{part}"), name: "Team".into(), owner: user.clone(), members: vec![Member::new("u_owner", "member")], ..Default::default() };
        org.settings.voice.think_mode = Some(cluaiz_core::FeatureState::Off);
        directory::save_org(&org)?;
        let project = Projects::shared().create("u_owner", &format!("Plan {part}"), Some(json!({ "icon": "x" })))?.project.id;
        let note = NoteStore::shared().add("the office opens at nine", "global", None, "active", false, "user", Vec::new(), 0)?.id;
        let chat = format!("s_{part}");
        store_for(&chat).set_header(&chat, HeaderChange { title: Some(Some("Chat".into())), owner: Some(Some(user.clone())), org_id: Some(Some(org.id.clone())), ..Default::default() })?;
        store_for(&chat).append(&chat, vec![NewEvent::new("message", json!({ "role": "user", "text": "hello" }))])?;
        Ok(Self { store: store.into(), url, user, org: org.id, project, note, chat })
    }

    fn id(&self, kind: &str) -> &str {
        match kind { "user" => &self.user, "org" => &self.org, "project" => &self.project, "note" => &self.note, _ => &self.chat }
    }

    fn file(&self, kind: &str) -> Result<PathBuf> {
        Ok(match kind {
            "user" => directory::user_dir(&self.user).join("user.json"),
            "org" => directory::org_dir(&self.org).join("org.json"),
            "project" => {
                let named = |entry: &std::fs::DirEntry| entry.file_name().to_string_lossy().starts_with("plan-");
                std::fs::read_dir(Projects::default_root())?.flatten().find(named).context("project folder")?.path().join(".agents").join("project.json")
            }
            "note" => super::memory_root().join("notes").join("notes.jsonl"),
            _ => super::memory_root().join("sessions").join(&self.chat).join("session.json"),
        })
    }

    /// The record as the store holds it
    fn raw(&self, kind: &str) -> Result<String> {
        if self.store == "files" {
            return Ok(std::fs::read_to_string(self.file(kind)?)?);
        }
        if kind != "session" {
            // Through the queue: what was saved just now may still wait in it
            let envelope: Value = serde_json::from_str(&config::record_store("db")?.record(kind, self.id(kind))?.context("record")?)?;
            return Ok(envelope["body"].as_str().context("body")?.into());
        }
        let (url, chat) = (self.url.clone(), self.chat.clone());
        if self.store == "mongodb" {
            return block(async move {
                let found = mongodb::Client::with_uri_str(&url).await?.database("cluaiz").collection::<mongodb::bson::Document>("cluaiz_sessions").find_one(mongodb::bson::doc! { "_id": chat }).await?;
                Ok(found.context("header")?.get_str("header")?.to_string())
            });
        }
        block(async move {
            let pool = sqlx::AnyPool::connect(&url).await?;
            let sql = if url.starts_with("sqlite") { "SELECT header FROM cluaiz_sessions WHERE session_id = ?" } else { "SELECT header FROM cluaiz_sessions WHERE session_id = $1" };
            Ok(sqlx::Row::try_get::<String, _>(&sqlx::query(sql).bind(chat).fetch_one(&pool).await?, 0)?)
        })
    }

    /// Puts `body` in the store in place of the record, past everything that checks it
    fn put_raw(&self, kind: &str, body: &str) -> Result<()> {
        if self.store == "files" {
            return Ok(std::fs::write(self.file(kind)?, body)?);
        }
        if kind != "session" {
            let store = config::named_store("db")?;
            let mut envelope: Value = serde_json::from_str(&config::record_store("db")?.record(kind, self.id(kind))?.context("record")?)?;
            envelope["body"] = json!(body);
            return store.put_record(kind, self.id(kind), envelope["org_id"].as_str().context("org")?, &envelope.to_string());
        }
        let (url, chat, body) = (self.url.clone(), self.chat.clone(), body.to_string());
        if self.store == "mongodb" {
            return block(async move {
                let sessions = mongodb::Client::with_uri_str(&url).await?.database("cluaiz").collection::<mongodb::bson::Document>("cluaiz_sessions");
                sessions.update_one(mongodb::bson::doc! { "_id": chat }, mongodb::bson::doc! { "$set": { "header": body } }).await?;
                Ok(())
            });
        }
        block(async move {
            let pool = sqlx::AnyPool::connect(&url).await?;
            let sql = if url.starts_with("sqlite") { "UPDATE cluaiz_sessions SET header = ? WHERE session_id = ?" } else { "UPDATE cluaiz_sessions SET header = $1 WHERE session_id = $2" };
            assert_eq!(sqlx::query(sql).bind(body).bind(chat).execute(&pool).await?.rows_affected(), 1);
            Ok(())
        })
    }
}

/// Every record as a later version may have written it, with fields this one does not know, also inside its parts
#[test]
fn fields_of_a_later_version_stay_when_a_record_is_changed() -> Result<()> {
    in_every_store("fields_of_a_later_version_stay_when_a_record_is_changed", |data| {
        let extra = json!({ "x_count": 18446744073709551615u64, "x_parts": [{ "a": 1.5 }, null, "text"], "x_team": { "id": "t1" } });
        for kind in KINDS {
            let mut record: Value = serde_json::from_str(data.raw(kind)?.trim())?;
            let mut add = |at: &str| record.pointer_mut(at).unwrap().as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            add("");
            if kind == "org" {
                ["/settings", "/settings/voice", "/members/0"].into_iter().for_each(add);
            }
            data.put_raw(kind, &format!("{record}\n"))?;
        }
        // Each is changed the way a client changes it
        let mut user = directory::user(&data.user)?.context("user")?;
        user.name = "Changed".into();
        directory::save_user(&user)?;
        let mut org = directory::org(&data.org)?.context("org")?;
        org.name = "Changed".into();
        org.settings.replace(serde_json::from_value(json!({ "delete_after_days": 5 }))?);
        directory::save_org(&org)?;
        let projects = Projects::shared();
        let project = projects.update(&data.project, projects.get(&data.project)?.context("project")?.project.revision, Some("Changed name"), None)?;
        let note = NoteStore::shared().update(&data.note, None, Some(true), 0)?.context("note")?.note;
        let header: SessionHeader = store_for(&data.chat).set_header(&data.chat, HeaderChange { title: Some(Some("Changed".into())), ..Default::default() })?;
        store_for(&data.chat).append(&data.chat, vec![NewEvent::new("message", json!({ "role": "user", "text": "more" }))])?;
        store_for(&data.chat).sync(&data.chat)?;

        for answer in [serde_json::to_string(&user)?, serde_json::to_string(&org)?, serde_json::to_string(&project)?, serde_json::to_string(&note)?, serde_json::to_string(&header)?] {
            assert!(!answer.contains("x_"), "not for a client: {answer}");
        }
        let file = data.store == "files" && std::fs::read_dir(Projects::default_root())?.flatten().any(|e| e.file_name() == "changed-name");
        for kind in KINDS {
            let saved = if kind == "project" && file { std::fs::read_to_string(project.folder.join(".agents/project.json"))? } else { data.raw(kind)? };
            let saved: Value = serde_json::from_str(saved.trim())?;
            assert!(saved.to_string().contains(if kind == "note" { "\"pinned\":true" } else { "Changed" }), "{kind} was changed: {saved}");
            let parts: &[&str] = if kind == "org" { &["", "/settings", "/settings/voice", "/members/0"] } else { &[""] };
            for part in parts {
                let at = saved.pointer(part).unwrap();
                assert!(extra.as_object().unwrap().iter().all(|(name, value)| at.get(name) == Some(value)), "{kind}{part}: {saved}");
            }
        }
        Ok(())
    })
}

/// One record of each kind is cut off, then empty: the others are still there, nothing is written over it, nobody
/// is let in by it, and it is named by its kind and id
#[test]
fn a_record_that_cannot_be_read_stops_nothing_and_stays() -> Result<()> {
    in_every_store("a_record_that_cannot_be_read_stops_nothing_and_stays", |data| {
        let projects = Projects::shared();
        directory::ensure_user("u_token_other")?;
        directory::save_org(&Org { id: "org_other".into(), owner: "u_token_other".into(), ..Default::default() })?;
        let project = projects.create("u_owner", "Other", None)?.project.id;
        let note = NoteStore::shared().add("a second note", "global", None, "active", false, "user", Vec::new(), 0)?.id;
        store_for("s_other").set_header("s_other", HeaderChange { owner: Some(Some("u_token_other".into())), ..Default::default() })?;
        let whole: Vec<String> = KINDS.iter().map(|kind| data.raw(kind)).collect::<Result<_>>()?;
        let first_note = whole[3].lines().next().context("note")?.to_string();
        let damaged = |body: &str, kind: &str, whole: &str| if kind == "note" && data.store == "files" { format!("{body}\n{}\n", whole.lines().last().unwrap()) } else { body.to_string() };

        for cut in [true, false] {
            for (kind, whole) in KINDS.iter().zip(&whole) {
                let one = if *kind == "note" { &first_note } else { whole };
                let body = if cut { &one[..one.len() / 2] } else { "" };
                data.put_raw(kind, &damaged(body, kind, whole))?;
            }
            // The rest goes on
            assert!(directory::list_users()?.iter().any(|u| u.id == "u_token_other"));
            assert!(directory::orgs_of("u_token_other")?.iter().any(|o| o.id == "org_other"));
            assert!(projects.list()?.iter().any(|f| f.project.id == project) && !projects.list()?.iter().any(|f| f.project.id == data.project));
            let notes = NoteStore::shared().all()?;
            assert!(notes.iter().any(|n| n.id == note) && !notes.iter().any(|n| n.id == data.note));
            let chats: Vec<String> = super::all_sessions(None).into_iter().map(|h| h.id).collect();
            assert!(chats.contains(&"s_other".into()) && !chats.contains(&data.chat), "{chats:?}");
            store_for("s_other").set_header("s_other", HeaderChange { title: Some(Some("still there".into())), ..Default::default() })?;

            // Nothing takes it for a missing one
            assert!(directory::user(&data.user).is_err() && directory::ensure_user(&data.user).is_err());
            assert!(directory::org(&data.org).is_err());
            let chat = store_for(&data.chat);
            assert!(chat.header(&data.chat).is_err() && chat.set_header(&data.chat, HeaderChange::default()).is_err());
            chat.append(&data.chat, vec![NewEvent::new("message", json!({ "role": "user", "text": "kept" }))])?;
            let _ = chat.sync(&data.chat);
            NoteStore::shared().add("a third note", "global", None, "active", false, "user", Vec::new(), 0)?;
            let theirs = SessionHeader { owner: Some("u_token_other".into()), org_id: Some(data.org.clone()), share: Some("org".into()), ..Default::default() };
            assert!(!directory::may_open(&theirs, &data.user) && !directory::may_open(&theirs, directory::LOCAL_USER));

            for (kind, whole) in KINDS.iter().zip(&whole) {
                let one = if *kind == "note" { &first_note } else { whole };
                let body = if cut { &one[..one.len() / 2] } else { "" };
                let saved = data.raw(kind)?;
                if *kind == "note" && data.store == "files" { assert!(cut && saved.lines().any(|line| line == body) || !cut && !saved.is_empty()); } else { assert_eq!(saved, body, "{kind} was written over"); }
                if *kind == "note" && data.store == "files" && !cut { continue; }
                let named = super::unreadable::list();
                assert!(named.iter().any(|r| r.kind == *kind && (r.id == data.id(kind) || data.store == "files")), "{kind}: {named:?}");
                assert!(!serde_json::to_string(&named)?.contains("office"), "content is named nowhere");
            }
        }
        // Repaired, they are back as they were
        for (kind, whole) in KINDS.iter().zip(&whole) {
            if *kind != "note" || data.store != "files" { data.put_raw(kind, whole)?; }
        }
        assert!(directory::user(&data.user)?.is_some() && directory::org(&data.org)?.is_some() && projects.get(&data.project)?.is_some());
        let header = store_for(&data.chat).header(&data.chat)?.context("header")?;
        assert_eq!((header.title.as_deref(), header.owner.as_deref()), (Some("Chat"), Some(data.user.as_str())));
        assert!(NoteStore::shared().all()?.iter().any(|n| n.id == data.note) || data.store == "files");
        let named = super::unreadable::list();
        assert!(!named.iter().any(|r| KINDS.iter().any(|kind| r.kind == *kind && r.id == data.id(kind))) || data.store == "files", "{named:?}");
        Ok(())
    })
}

/// Two Engines on one database write one record at the same moment: both writes are taken, and the store does not
/// count as away
#[test]
fn two_writers_of_one_record_do_not_refuse_each_other() -> Result<()> {
    in_every_store("two_writers_of_one_record_do_not_refuse_each_other", |data| {
        if data.store == "files" { return Ok(()); }
        let (kind, both) = (format!("t{}", &uuid::Uuid::new_v4().simple().to_string()[..20]), std::sync::Barrier::new(2));
        let write = || -> Result<()> {
            // A connection of its own, as another Engine has it
            let wait = std::time::Duration::from_secs(10);
            let store: Box<dyn EventStore> = match data.store.as_str() {
                "mongodb" => Box::new(Generic::new(DocumentBackend::connect(&data.url, None, wait)?)),
                _ => Box::new(Generic::new(SqlBackend::connect(&data.url, wait)?)),
            };
            // The other writer waits for each round, so an error ends the test only after the last one
            let rounds = (0..60).map(|n| { both.wait(); store.put_record(&kind, &n.to_string(), &data.org, "body") });
            rounds.collect::<Vec<_>>().into_iter().collect()
        };
        let (one, two) = std::thread::scope(|threads| { let other = threads.spawn(write); (write(), other.join().unwrap()) });
        one?;
        two?;
        assert_eq!(config::record_store("db")?.records(&kind)?.len(), 60);
        Ok(())
    })
}

/// An Engine is killed while it changes every kind of record again and again: each is whole, as it was before or after
/// one of the changes, and none is missing
#[test]
fn a_stop_in_the_middle_of_a_write_leaves_every_record_whole() -> Result<()> {
    const WRITER: &str = "CLUAIZ_SAVED_WRITER";
    if let Ok(record) = std::env::var(WRITER) {
        return write_until_killed(&serde_json::from_str(&record)?);
    }
    in_every_store("a_stop_in_the_middle_of_a_write_leaves_every_record_whole", |data| {
        let record = json!({ "user": data.user, "org": data.org, "project": data.project, "note": data.note, "chat": data.chat });
        let mut changes = Vec::new();
        for wait in [350u64, 410, 470, 530, 590, 650] {
            let mut writer = std::process::Command::new(std::env::current_exe()?)
                .args(["memory::saved_data::a_stop_in_the_middle_of_a_write_leaves_every_record_whole", "--exact"])
                .env(WRITER, record.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
            std::thread::sleep(std::time::Duration::from_millis(wait));
            assert!(writer.try_wait()?.is_none(), "it was still writing");
            writer.kill()?;
            writer.wait()?;
            let user = directory::user(&data.user)?.context("user")?;
            let org = directory::org(&data.org)?.context("org")?;
            let project = Projects::shared().get(&data.project)?.context("project")?.project;
            let notes = NoteStore::shared().all()?;
            let note = notes.iter().find(|n| n.id == data.note).context("note")?;
            let header = store_for(&data.chat).header(&data.chat)?.context("header")?;
            assert_eq!((org.owner.as_str(), org.members.len(), note.text.as_str(), header.owner.as_deref()), (data.user.as_str(), 1, "the office opens at nine", Some(data.user.as_str())));
            assert_eq!(project.app, Some(json!({ "icon": "x" })));
            changes.push(user.name.trim_start_matches("change ").parse::<u64>().unwrap_or(0));
        }
        assert!(changes.windows(2).any(|pair| pair[0] != pair[1]), "it did write: {changes:?}");
        assert!(super::unreadable::list().is_empty() || data.store != "files", "{:?}", super::unreadable::list());
        Ok(())
    })
}

fn write_until_killed(record: &Value) -> Result<()> {
    let id = |kind: &str| record[kind].as_str().unwrap_or_default().to_string();
    let (projects, chat) = (Projects::shared(), id("chat"));
    let filler = "x".repeat(20_000);
    for n in std::process::id() as u64 * 1000.. {
        let mut user = directory::user(&id("user"))?.context("user")?;
        user.name = format!("change {n}");
        directory::save_user(&user)?;
        let mut org = directory::org(&id("org"))?.context("org")?;
        org.name = format!("{n}{filler}");
        directory::save_org(&org)?;
        projects.touch(&id("project"))?;
        NoteStore::shared().update(&id("note"), None, Some(n % 2 == 0), 0)?;
        store_for(&chat).set_header(&chat, HeaderChange { title: Some(Some(format!("{n}{filler}"))), ..Default::default() })?;
    }
    Ok(())
}
