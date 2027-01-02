//! `artifacts.*` through the real router, each test in a process with a Cluaiz home of its own.
#[path = "support/home.rs"]
mod home;

use anyhow::{Context, Result};
use axum::{body::Body, http::Request};
use cluaiz_agents::memory::directory::{self, Member, LOCAL_USER};
use cluaiz_agents::workspace::projects::Projects;
use home::{child, isolated, World, CHILD, OWNER};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tower::ServiceExt;

impl World {
    async fn page(&self, who: &str, chat: &str, key: &str, title: &str, text: &str) -> Result<Value> {
        self.ok(who, "artifacts.save", page(chat, key, title, text)).await
    }

    async fn list(&self, who: &str, params: Value) -> Result<Vec<Value>> {
        Ok(self.ok(who, "artifacts.list", params).await?["artifacts"].as_array().context("artifacts")?.clone())
    }

    async fn text(&self, id: &Value, version: Option<u32>) -> Result<String> {
        Ok(self.ok(OWNER, "artifacts.get", json!({ "id": id, "version": version })).await?["text"].as_str().context("text")?.to_string())
    }
}

/// The one place of every artifact
fn root(w: &World) -> PathBuf {
    w.home.join("workspace/.artifact")
}

fn folder(w: &World, id: &Value) -> PathBuf {
    let id = id.as_str().unwrap_or("no id");
    // What was made in the organisation of these tests lies with it
    [w.home.join("organisations/org_team/.artifact").join(id), root(w).join(id)].into_iter().find(|place| place.exists()).unwrap_or_else(|| root(w).join(id))
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        match entry.file_type()?.is_dir() {
            true => copy(&entry.path(), &to.join(entry.file_name()))?,
            false => std::fs::copy(entry.path(), to.join(entry.file_name())).map(|_| ())?,
        }
    }
    Ok(())
}

fn page(chat: &str, key: &str, title: &str, text: &str) -> Value {
    json!({ "session_id": chat, "key": key, "title": title, "type": "page", "extension": "html", "text": text })
}

/// What lies in a folder; in the place of the artifacts without the list of deleted saves
fn folders(place: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(place).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).filter(|name| name != ".removed").collect();
    names.sort();
    names
}

#[test]
fn a_repeated_save_is_one_item_and_a_changed_one_is_a_version() -> Result<()> {
    isolated("a_repeated_save_is_one_item_and_a_changed_one_is_a_version", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let first = w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?;
        assert_eq!((first["saved"].as_str(), first["artifact"]["version"].as_u64()), (Some("new"), Some(1)));
        let id = &first["artifact"]["id"];
        assert_eq!(w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?["saved"], "same");
        let second = w.page(OWNER, &chat, "m2:0", "Shop", "<html>2").await?;
        assert_eq!((&second["saved"], &second["artifact"]["id"], &second["artifact"]["version"]), (&json!("version"), id, &json!(2)));
        // The first window repeats what it knows: nothing goes back
        assert_eq!(w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?["artifact"]["version"], 2);
        assert_eq!((w.text(id, None).await?, w.text(id, Some(1)).await?), ("<html>2".into(), "<html>1".into()));
        // Renamed by the user, the chat still finds it by the title it uses
        w.ok(OWNER, "artifacts.update", json!({ "id": id, "title": "My shop", "starred": true, "pinned": true })).await?;
        let third = w.page(OWNER, &chat, "m3:0", "Shop", "<html>3").await?;
        assert_eq!((&third["artifact"]["id"], &third["artifact"]["title"], &third["artifact"]["starred"]), (id, &json!("My shop"), &json!(true)));
        // Another type, title or chat is another item; the open item is asked for by its id
        let mut drawing = page(&chat, "m4:0", "Shop", "<svg>");
        (drawing["type"], drawing["extension"]) = (json!("drawing"), json!("svg"));
        assert_eq!(w.ok(OWNER, "artifacts.save", drawing).await?["saved"], "new");
        assert_eq!(w.page(OWNER, &chat, "m5:0", "Other", "<html>").await?["saved"], "new");
        let other = w.chat(OWNER, None).await?;
        assert_eq!(w.page(OWNER, &other, "m1:0", "Shop", "<html>1").await?["saved"], "new");
        let mut open = page(&other, "m9:0", "Whatever", "<html>4");
        open["id"] = id.clone();
        let open = w.ok(OWNER, "artifacts.save", open).await?;
        assert_eq!((&open["artifact"]["id"], &open["artifact"]["version"], &open["artifact"]["title"]), (id, &json!(4), &json!("My shop")));
        assert_eq!(w.list(OWNER, json!({})).await?.len(), 4);
        // An old version becomes the newest one, and nothing in between is lost
        let back = w.ok(OWNER, "artifacts.restore", json!({ "id": id, "version": 1 })).await?;
        assert_eq!((back["version"].as_u64(), w.text(id, None).await?, w.text(id, Some(4)).await?), (Some(5), "<html>1".into(), "<html>4".into()));
        // Bytes that are no text come back as they were
        let picture = json!({ "session_id": chat, "key": "p", "title": "Dot", "type": "picture", "extension": "png", "data_base64": "iVBORw0KGgr/" });
        let picture = w.ok(OWNER, "artifacts.save", picture).await?;
        assert_eq!(w.ok(OWNER, "artifacts.get", json!({ "id": picture["artifact"]["id"] })).await?["data_base64"], "iVBORw0KGgr/");
        Ok(())
    })
}

#[test]
fn saves_at_the_same_moment_lose_nothing() -> Result<()> {
    isolated("saves_at_the_same_moment_lose_nothing", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let twice = futures::future::join_all((0..16).map(|_| w.page(OWNER, &chat, "m1:0", "Shop", "<html>same"))).await;
        let saved: Vec<Value> = twice.into_iter().collect::<Result<_>>()?;
        assert_eq!(saved.iter().filter(|s| s["saved"] == "new").count(), 1);
        assert_eq!(saved.iter().filter(|s| s["saved"] == "same").count(), 15);
        let texts: Vec<String> = (0..12).map(|n| format!("<html>{n}")).collect();
        let keys: Vec<String> = (0..12).map(|n| format!("k{n}")).collect();
        let many = futures::future::join_all(texts.iter().zip(&keys).map(|(text, key)| w.page(OWNER, &chat, key, "Shop", text))).await;
        many.into_iter().collect::<Result<Vec<_>>>()?;
        let items = w.list(OWNER, json!({})).await?;
        assert_eq!((items.len(), items[0]["version"].as_u64()), (1, Some(13)));
        let mut found = Vec::new();
        for n in 2..=13 {
            found.push(w.text(&items[0]["id"], Some(n)).await?);
        }
        found.sort();
        let mut texts = texts;
        texts.sort();
        assert_eq!(found, texts);
        Ok(())
    })
}

#[test]
fn a_deleted_item_is_gone_and_a_late_save_brings_nothing_back() -> Result<()> {
    isolated("a_deleted_item_is_gone_and_a_late_save_brings_nothing_back", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?["artifact"]["id"].clone();
        w.page(OWNER, &chat, "m2:0", "Shop", "<html>2").await?;
        // As the bin of the system would keep it
        let (at, bin) = (folder(&w, &id), w.home.join("bin of the system"));
        copy(&at, &bin)?;
        assert_eq!(w.ok(OWNER, "artifacts.delete", json!({ "id": id, "mode": "permanent" })).await?, json!({ "id": id, "went": "permanent" }));
        assert!(!at.exists() && folders(&root(&w)).is_empty() && w.list(OWNER, json!({})).await?.is_empty());
        for (method, params) in [("artifacts.get", json!({ "id": id })), ("artifacts.delete", json!({ "id": id })), ("artifacts.restore", json!({ "id": id, "version": 1 }))] {
            assert_eq!(w.no(OWNER, method, params).await?, "artifact_not_found", "{method}");
        }
        // Another window saves what it still shows, each version of it
        for (key, text) in [("m1:0", "<html>1"), ("m2:0", "<html>2")] {
            let mut late = page(&chat, key, "Shop", text);
            assert_eq!(w.no(OWNER, "artifacts.save", late.clone()).await?, "artifact_deleted");
            late["id"] = id.clone();
            assert_eq!(w.no(OWNER, "artifacts.save", late).await?, "artifact_deleted");
        }
        assert!(w.list(OWNER, json!({})).await?.is_empty());
        // New content is new work, also when it names the deleted item
        let mut open = page(&chat, "m3:0", "Shop", "<html>3");
        open["id"] = id.clone();
        let new = w.ok(OWNER, "artifacts.save", open).await?;
        assert!(new["saved"] == "new" && new["artifact"]["id"] != id, "{new}");

        // Put back from the bin it is an item as before: read, saved again, changed, deleted
        copy(&bin, &at)?;
        assert_eq!((w.text(&id, None).await?, w.text(&id, Some(1)).await?), ("<html>2".into(), "<html>1".into()));
        let late = w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?;
        assert_eq!((&late["saved"], &late["artifact"]["id"]), (&json!("same"), &id));
        let mut open = page(&chat, "m4:0", "Shop", "<html>4");
        open["id"] = id.clone();
        assert_eq!(w.ok(OWNER, "artifacts.save", open).await?["artifact"]["version"], 3);
        assert_eq!(w.ok(OWNER, "artifacts.restore", json!({ "id": id, "version": 1 })).await?["version"], 4);
        assert_eq!(w.list(OWNER, json!({})).await?.len(), 2);
        // A file of the user in that folder is not the Engine's to remove for good
        std::fs::write(at.join("mine.txt"), "mine")?;
        w.ok(OWNER, "artifacts.delete", json!({ "id": id, "mode": "permanent" })).await?;
        assert_eq!((folders(&at), w.list(OWNER, json!({})).await?.len()), (vec!["mine.txt".to_string()], 1));
        assert_eq!(w.no(OWNER, "artifacts.save", page(&chat, "m4:0", "Shop", "<html>4")).await?, "artifact_deleted");

        // There is no Trash of the Engine
        for (method, params) in [("artifacts.delete", json!({ "id": id, "forever": true })), ("artifacts.list", json!({ "trash": true })), ("artifacts.restore", json!({ "id": id })),
            ("config.set", json!({ "section": "artifacts", "patch": { "trash_days": 5 } }))] {
            assert_eq!(w.no(OWNER, method, params).await?, "invalid_params", "{method}");
        }
        // What is remembered of the deleted saves goes with the chat
        assert_eq!(std::fs::read_dir(root(&w).join(".removed"))?.count(), 1);
        w.ok(OWNER, "sessions.delete", json!({ "session_id": chat })).await?;
        assert_eq!(std::fs::read_dir(root(&w).join(".removed"))?.count(), 0);
        Ok(())
    })
}

#[test]
fn only_a_kept_chat_saves_and_the_item_outlives_it() -> Result<()> {
    isolated("only_a_kept_chat_saves_and_the_item_outlives_it", |w| async move {
        // A temporary chat has no session of the Engine, whatever id it names
        assert_eq!(w.no(OWNER, "artifacts.save", page("7d0c8f3e-temporary", "m1:0", "Shop", "<html>")).await?, "session_not_found");
        let project = Projects::shared().create("u_owner", "Alpha", None)?;
        let project = project.project.id.as_str();
        let (chat, own) = (w.chat(OWNER, Some(project)).await?, w.chat("ann", None).await?);
        let id = w.page(OWNER, &chat, "m1:0", "Shop", "<html>1").await?["artifact"]["id"].clone();
        let hers = w.page("ann", &own, "m1:0", "Mine", "<html>1").await?["artifact"]["id"].clone();
        w.ok(OWNER, "sessions.delete", json!({ "session_id": chat })).await?;
        w.ok("ann", "sessions.delete", json!({ "session_id": own })).await?;
        let kept = &w.list(OWNER, json!({ "project_id": project })).await?[0];
        // A chat that is gone is open to nobody, so it is not named either
        assert!(kept["id"] == id && kept["session_id"].is_null() && kept["message_id"].is_null(), "{kept}");
        assert_eq!(w.text(&id, None).await?, "<html>1");
        assert_eq!(w.ok(OWNER, "artifacts.update", json!({ "id": id, "title": "Kept" })).await?["title"], "Kept");
        assert_eq!(w.list("ann", json!({})).await?[0]["id"], hers);
        // The chat is gone; that opens its items to nobody
        assert!(w.list("bob", json!({})).await?.is_empty());
        for (who, id) in [("ann", &id), ("bob", &id), ("bob", &hers), (OWNER, &hers)] {
            assert_eq!(w.no(who, "artifacts.get", json!({ "id": id })).await?, "artifact_not_found");
        }
        assert_eq!(w.no(OWNER, "artifacts.save", page(&chat, "m1:0", "Shop", "<html>1")).await?, "session_not_found");
        Ok(())
    })
}

/// Two people in one organisation with a shared project; Ann is also its admin and an admin of the owner's Personal
#[test]
fn an_item_is_only_for_its_owner() -> Result<()> {
    isolated("an_item_is_only_for_its_owner", |w| async move {
        w.ok("ann", "sessions.list", json!({})).await?;
        w.ok("bob", "sessions.list", json!({})).await?;
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        for (who, role) in [("u_token_ann", "admin"), ("u_token_bob", "member")] {
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": who, "role": role })).await?;
        }
        let mut personal = directory::org(&directory::personal_org(LOCAL_USER))?.context("organisation")?;
        personal.members = vec![Member::new("u_token_ann", "admin")];
        directory::save_org(&personal)?;
        w.ok(OWNER, "users.switch", json!({ "org_id": "org_team" })).await?;
        let project = w.ok(OWNER, "projects.create", json!({ "name": "Launch" })).await?["id"].as_str().context("project")?.to_string();
        w.ok(OWNER, "projects.update", json!({ "id": project, "revision": 1, "share": "org" })).await?;
        let start = w.ok(OWNER, "system.events", json!({ "limit": 1 })).await?["latest_seq"].clone();

        // Everybody saves into the shared project, and has what is their own
        let mut ids = Vec::new();
        for who in [OWNER, "ann", "bob"] {
            let chat = w.chat(who, Some(&project)).await?;
            w.page(who, &chat, "m1:0", "Shop", "<html>1").await?;
            let made = w.page(who, &chat, "m2:0", "Shop", "<html>2").await?["artifact"].clone();
            assert_eq!((&made["project_id"], &made["session_id"], &made["version"]), (&json!(project), &json!(chat), &json!(2)));
            ids.push(made["id"].clone());
        }
        // The owner is in both organisations: which one is open changes nothing
        for org in ["org_team", "org_u_owner"] {
            w.ok(OWNER, "users.switch", json!({ "org_id": org })).await?;
            for (who, id) in [OWNER, "ann", "bob"].into_iter().zip(&ids) {
                for filter in [json!({}), json!({ "project_id": project }), json!({ "query": "shop" })] {
                    let found = w.ok(who, "artifacts.list", filter).await?;
                    assert!(found["total"] == 1 && found["artifacts"][0]["id"] == *id, "{who} in {org}: {found}");
                }
                assert!(w.list(who, json!({ "personal": true })).await?.is_empty());
                assert_eq!(w.ok(who, "artifacts.get", json!({ "id": id })).await?.get("path").is_some(), who == OWNER);
            }
        }
        // Another's item gets what an unknown id gets, also from an admin of the project's organisation
        for (at, who) in [OWNER, "ann", "bob"].into_iter().enumerate() {
            for id in ids.iter().filter(|id| **id != ids[at]) {
                for (method, extra) in [("artifacts.get", json!({})), ("artifacts.get", json!({ "version": 1, "content": false })), ("artifacts.update", json!({ "title": "x" })), ("artifacts.update", json!({ "starred": true })),
                    ("artifacts.delete", json!({})), ("artifacts.restore", json!({ "version": 1 })), ("artifacts.separate", json!({ "version": 1 }))] {
                    let ask = |id: &Value| {
                        let mut params = extra.clone();
                        params["id"] = id.clone();
                        w.reply(who, method, params)
                    };
                    let unknown = ask(&json!("a_00000000000000000000000000000000")).await?["error"].clone();
                    assert!(unknown["data"]["type"] == "artifact_not_found" && ask(id).await?["error"] == unknown, "{who} {method}");
                }
            }
        }
        // Naming the id of another's item in a save makes an own item and says nothing about it
        let bobs = w.chat("bob", None).await?;
        let mut guess = page(&bobs, "b1", "Shop", "<html>b");
        guess["id"] = ids[0].clone();
        let guess = w.ok("bob", "artifacts.save", guess).await?;
        assert!(guess["saved"] == "new" && !ids.contains(&guess["artifact"]["id"]) && guess["artifact"]["project_id"].is_null(), "{guess}");

        w.ok(OWNER, "artifacts.update", json!({ "id": ids[0], "starred": true })).await?;
        w.ok("ann", "artifacts.delete", json!({ "id": ids[1] })).await?;
        for (who, mine) in [(OWNER, vec![&ids[0]]), ("ann", vec![&ids[1]]), ("bob", vec![&ids[2], &guess["artifact"]["id"]])] {
            let events = w.ok(who, "system.events", json!({ "after": start })).await?["events"].as_array().context("events")?.clone();
            let mut told: Vec<Value> = events.iter().filter(|e| e["name"].as_str().is_some_and(|n| n.starts_with("artifact."))).map(|e| e["data"]["id"].clone()).collect();
            told.dedup();
            assert_eq!(told.iter().collect::<Vec<_>>(), mine, "{who}");
        }
        // A caller who waits is not woken by what it may not know of
        let latest = w.ok(OWNER, "system.events", json!({ "limit": 1 })).await?["latest_seq"].clone();
        let since = std::time::Instant::now();
        let (waited, _) = tokio::join!(w.ok("bob", "system.events", json!({ "after": latest, "wait_ms": 600 })), async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            w.ok(OWNER, "artifacts.update", json!({ "id": ids[0], "starred": false })).await
        });
        assert!(waited?["events"].as_array().is_some_and(Vec::is_empty) && since.elapsed().as_millis() >= 550);
        Ok(())
    })
}

/// The project, the chat and the organisation of an item go; the item stays with its owner
#[test]
fn an_item_outlives_its_project_and_its_organisation() -> Result<()> {
    isolated("an_item_outlives_its_project_and_its_organisation", |w| async move {
        let record = |id: &Value| -> Result<Value> { Ok(serde_json::from_slice(&std::fs::read(folder(&w, id).join("artifact.json"))?)?) };
        w.ok("ann", "sessions.list", json!({})).await?;
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": "u_token_ann", "role": "member" })).await?;
        w.ok(OWNER, "users.switch", json!({ "org_id": "org_team" })).await?;
        let project = w.ok(OWNER, "projects.create", json!({ "name": "Launch" })).await?["id"].as_str().context("project")?.to_string();
        w.ok(OWNER, "projects.update", json!({ "id": project, "revision": 1, "share": "org" })).await?;
        let chat = w.chat("ann", Some(&project)).await?;
        let id = w.page("ann", &chat, "m1:0", "Shop", "<html>1").await?["artifact"]["id"].clone();
        let kept = record(&id)?;
        assert!(!root(&w).join(id.as_str().context("id")?).exists(), "it lies with its organisation");
        assert_eq!((&kept["owner"], &kept["org_id"], &kept["project_id"], &kept["versions"][0]["made_by"]), (&json!("u_token_ann"), &json!("org_team"), &json!(project), &json!("u_token_ann")));

        // Out of the organisation she no longer knows the project, and still has what she made
        w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": "u_token_ann" })).await?;
        let mine = w.list("ann", json!({ "personal": true })).await?;
        assert!(mine.len() == 1 && mine[0]["id"] == id && mine[0]["project_id"].is_null(), "{mine:?}");
        assert!(w.list("ann", json!({ "project_id": project })).await?.is_empty() && w.list(OWNER, json!({})).await?.is_empty());

        w.ok(OWNER, "projects.unlink", json!({ "id": project })).await?;
        cluaiz_agents::workspace::org_end::projects_to_personal("org_team")?;
        assert_eq!(record(&id)?["org_id"], "org_u_token_ann");
        assert!(root(&w).join(id.as_str().context("id")?).join("artifact.json").is_file(), "and in the workspace when it is hers alone");
        w.ok("ann", "sessions.delete", json!({ "session_id": chat })).await?;
        let shown = w.ok("ann", "artifacts.get", json!({ "id": id })).await?;
        assert!(shown["text"] == "<html>1" && shown["artifact"]["session_id"].is_null() && shown["versions"][0]["session_id"].is_null(), "{shown}");
        Ok(())
    })
}

/// A star belongs to a person, and an item whose owner is not known to the machine's own user
#[test]
fn a_star_is_the_persons_and_a_lost_item_the_machines() -> Result<()> {
    isolated("a_star_is_the_persons_and_a_lost_item_the_machines", |w| async move {
        let chat = w.chat("ann", None).await?;
        let id = w.page("ann", &chat, "m1:0", "Shop", "<html>1").await?["artifact"]["id"].clone();
        w.ok("ann", "artifacts.update", json!({ "id": id, "starred": true })).await?;
        let path = folder(&w, &id).join("artifact.json");
        let mut record: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(record["marks"], json!({ "u_token_ann": { "starred": true, "pinned": false } }));
        // Handed to somebody else, the star stays with who set it; what a later version adds stays too
        record["owner"] = json!("u_token_bob");
        record["share"] = json!("org");
        std::fs::write(&path, record.to_string())?;
        assert!(w.list("ann", json!({})).await?.is_empty());
        assert_eq!(w.list("bob", json!({ "starred": false })).await?.len(), 1);
        let bobs = w.ok("bob", "artifacts.update", json!({ "id": id, "pinned": true })).await?;
        // Ann's chat is not open to Bob
        assert!(bobs["pinned"] == true && bobs["starred"] == false && bobs["session_id"].is_null(), "{bobs}");
        let record: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!((&record["share"], &record["marks"]["u_token_ann"]["starred"]), (&json!("org"), &json!(true)));

        std::fs::write(&path, "{ \"title\": \"Sh")?;
        for who in ["ann", "bob"] {
            assert!(w.list(who, json!({})).await?.is_empty());
            assert_eq!(w.no(who, "artifacts.get", json!({ "id": id })).await?, "artifact_not_found");
        }
        assert_eq!((w.list(OWNER, json!({})).await?.len(), w.text(&id, None).await?), (1, "<html>1".into()));
        Ok(())
    })
}

#[test]
fn only_the_owner_on_this_machine_gets_a_path() -> Result<()> {
    isolated("only_the_owner_on_this_machine_gets_a_path", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1", "Shop", "<html>").await?["artifact"]["id"].clone();
        for (peer, shown) in [("127.0.0.1:9", true), ("[::ffff:127.0.0.1]:9", true), ("192.168.1.7:9", false), ("[2001:db8::1]:9", false)] {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "artifacts.get", "params": { "id": id } }).to_string();
            let mut request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json").header("authorization", format!("Bearer {OWNER}")).body(Body::from(body))?;
            request.extensions_mut().insert(axum::extract::ConnectInfo(peer.parse::<std::net::SocketAddr>()?));
            let response = w.router.clone().oneshot(request).await?;
            let reply: Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await?)?;
            assert_eq!((&reply["result"]["text"], reply["result"].get("path").is_some()), (&json!("<html>"), shown), "{peer} {reply}");
        }
        Ok(())
    })
}

#[test]
fn a_title_never_decides_a_path() -> Result<()> {
    isolated("a_title_never_decides_a_path", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let long = "very long ".repeat(100);
        let hindi = "तिमाही की पूरी रिपोर्ट और बिक्री के आंकड़े ".repeat(6);
        let titles = ["..", "../../../escape", r"..\..\escape", "C:\\Windows\\x", "/etc/passwd", "CON", "nul.txt", "Com1", "LPT¹.a", "ends with dots...", " . ", "a\u{202e}gnp.exe", "a\nb\tc",
            "artifact.json", "artifact", "versions", ".part-x", ".hidden", "~", "x:stream", &long, &hindi, "Report", "Report", "report", "😀"];
        let mut places = Vec::new();
        for (n, title) in titles.iter().enumerate() {
            let mut new = page(&chat, &format!("m{n}"), title, &format!("<html>{n}"));
            // The same title twice in one chat would be a version
            new["session_id"] = json!(w.chat(OWNER, None).await?);
            let saved = w.ok(OWNER, "artifacts.save", new).await?;
            assert_eq!(saved["saved"], "new", "{title}");
            assert_eq!(w.text(&saved["artifact"]["id"], None).await?, format!("<html>{n}"), "{title}");
            places.push(folder(&w, &saved["artifact"]["id"]));
        }
        assert_eq!(folders(&root(&w)).len(), titles.len());
        let mut names = Vec::new();
        for place in &places {
            let file = folders(place).into_iter().find(|name| name.ends_with(".html")).context("file")?;
            let base = file.split('.').next().unwrap_or_default().to_uppercase();
            assert!(file.len() <= 190 && !file.starts_with('.') && !file.contains(['/', '\\', ':', '\n', '\u{202e}']), "{file}");
            assert!(!["CON", "NUL", "COM1", "LPT¹"].contains(&base.as_str()), "{file}");
            assert!(place.join("artifact.json").is_file() && folders(place).len() == 3, "{file}");
            names.push(file);
        }
        assert!(names.iter().filter(|name| *name == "Report.html").count() == 2 && names.iter().any(|name| name.starts_with("तिमाही")), "{names:?}");
        assert!(!w.home.join("escape").exists() && !w.home.join("workspace/escape").exists());
        for (field, value) in [("extension", json!("../x")), ("extension", json!("")), ("extension", json!("html.exe")), ("title", json!(" \n ")), ("type", json!("program")), ("key", json!(""))] {
            let mut bad = page(&chat, "bad", "Bad", "<html>");
            bad[field] = value;
            assert_eq!(w.no(OWNER, "artifacts.save", bad).await?, "invalid_params", "{field}");
        }
        Ok(())
    })
}

#[test]
fn a_project_folder_holds_no_artifact() -> Result<()> {
    isolated("a_project_folder_holds_no_artifact", |w| async move {
        let code = tempfile::tempdir()?;
        std::fs::write(code.path().join("main.rs"), "fn main() {}")?;
        let (linked, _) = Projects::shared().link("u_owner", code.path(), Some("Code"), None)?;
        let own = Projects::shared().create("u_owner", "Artifacts", None)?;
        // The name is free: the items have a place of their own
        assert!(own.folder.ends_with(&own.project.id));
        let before = folders(&own.folder);
        let mut ids = Vec::new();
        for project in [&linked, &own] {
            let chat = w.chat(OWNER, Some(&project.project.id)).await?;
            ids.push(w.page(OWNER, &chat, "m1", "Shop", "<html>").await?["artifact"]["id"].clone());
        }
        assert_eq!((folders(code.path()), folders(&own.folder)), (vec!["main.rs".to_string()], before));
        assert!(!linked.folder.join("artifacts").exists());
        let mut places: Vec<_> = ids.iter().filter_map(Value::as_str).map(str::to_string).collect();
        places.sort();
        assert_eq!(folders(&root(&w)), places);
        assert_eq!(folders(&folder(&w, &ids[0])), ["Shop.html", "artifact.json", "versions"]);
        // A renamed project, and one that is removed
        Projects::shared().update(&own.project.id, 1, Some("After"), None)?;
        assert_eq!(w.list(OWNER, json!({ "project_id": own.project.id })).await?[0]["id"], ids[1]);
        w.ok(OWNER, "projects.unlink", json!({ "id": own.project.id })).await?;
        assert_eq!(w.list(OWNER, json!({ "personal": true })).await?[0]["id"], ids[1]);
        assert_eq!(w.text(&ids[1], None).await?, "<html>");
        Projects::shared().link("u_owner", &root(&w), None, None).err().context("the folder of the artifacts is no project")?;
        Ok(())
    })
}

/// Folders of the time before `.artifact` are ordinary files: not listed, not changed
#[test]
fn a_folder_of_the_old_places_is_left_alone() -> Result<()> {
    isolated("a_folder_of_the_old_places_is_left_alone", |w| async move {
        let project = Projects::shared().create("u_owner", "Alpha", None)?;
        let old = [w.home.join("workspace/artifacts/Shop"), project.folder.join("artifacts/Shop"), w.home.join("memory/users/u_token_ann/artifacts/Shop")];
        let record = json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10", "title": "Shop", "type": "page", "file": "Shop.html", "chat_title": "Shop", "project_id": null, "folder": "Shop", "created": "", "updated": "",
            "starred": true, "pinned": false, "deleted": null, "versions": [{ "number": 1, "created": "", "size": 6, "extension": "html", "sha256": "", "session_id": null, "message_id": null }], "seen": [] });
        for place in &old {
            std::fs::create_dir_all(place)?;
            std::fs::write(place.join("artifact.json"), record.to_string())?;
            std::fs::write(place.join("Shop.html"), "<html>")?;
        }
        let chat = w.chat(OWNER, Some(&project.project.id)).await?;
        w.page(OWNER, &chat, "m1", "Shop", "<html>new").await?;
        assert_eq!((w.list(OWNER, json!({})).await?.len(), w.list("ann", json!({})).await?.len()), (1, 0));
        for place in &old {
            assert_eq!((folders(place), std::fs::read_to_string(place.join("artifact.json"))?), (vec!["Shop.html".to_string(), "artifact.json".to_string()], record.to_string()));
        }
        let read = w.ok(OWNER, "fs.read", json!({ "path": old[0].join("Shop.html") })).await?;
        assert_eq!(read["text"], "<html>");
        Ok(())
    })
}

#[test]
fn the_list_survives_what_a_person_does_to_the_folders() -> Result<()> {
    isolated("the_list_survives_what_a_person_does_to_the_folders", |w| async move {
        let place = root(&w);
        let chat = w.chat(OWNER, None).await?;
        let mut ids = Vec::new();
        for name in ["Gone", "Copied", "Renamed", "Damaged", "Empty"] {
            w.page(OWNER, &chat, &format!("{name}1"), name, "<html>1").await?;
            ids.push(w.page(OWNER, &chat, &format!("{name}2"), name, "<html>2").await?["artifact"]["id"].clone());
        }
        let at = |n: usize| folder(&w, &ids[n]);
        std::fs::remove_dir_all(at(0))?;
        copy(&at(1), &place.join(format!("{} - Copy", ids[1].as_str().unwrap_or_default())))?;
        std::fs::rename(at(2), place.join("By hand"))?;
        std::fs::write(at(3).join("artifact.json"), "{ \"title\": \"a_")?;
        std::fs::remove_file(at(4).join("Empty.html"))?;
        std::fs::create_dir_all(place.join("holiday"))?;
        std::fs::write(place.join("holiday/me.png"), "not ours")?;
        std::fs::write(place.join("loose.txt"), "not ours")?;

        // A folder that has not the name of an item is not one: a copy, a renamed one, the user's own
        let items = w.list(OWNER, json!({})).await?;
        let of = |title: &str| items.iter().filter(|i| i["title"] == title).map(|i| i["id"].clone()).collect::<Vec<_>>();
        assert_eq!((items.len(), of("Copied"), of("Damaged"), of("Empty")), (3, vec![ids[1].clone()], vec![ids[3].clone()], vec![ids[4].clone()]), "{items:?}");
        for id in [json!("By hand"), json!("holiday"), json!("../holiday"), json!("."), json!(""), ids[2].clone()] {
            assert_eq!(w.no(OWNER, "artifacts.get", json!({ "id": id })).await?, "artifact_not_found", "{id}");
        }
        std::fs::rename(place.join("By hand"), at(2))?;
        assert_eq!(w.text(&ids[2], None).await?, "<html>2");
        // A damaged record: title, type and versions come from the files, and the damaged one is kept
        let damaged = &ids[3];
        assert_eq!((w.text(damaged, None).await?, w.text(damaged, Some(1)).await?), ("<html>2".into(), "<html>1".into()));
        assert_eq!(w.ok(OWNER, "artifacts.update", json!({ "id": damaged, "pinned": true })).await?["id"], *damaged);
        assert!(w.list(OWNER, json!({ "pinned": true })).await?.len() == 1 && at(3).join("artifact.json.damaged").is_file());
        assert_eq!(w.no(OWNER, "artifacts.get", json!({ "id": ids[4] })).await?, "artifact_file_missing");
        assert_eq!(w.text(&ids[4], Some(1)).await?, "<html>1");
        // Removed by hand and made again
        assert_eq!(w.page(OWNER, &chat, "Gone3", "Gone", "<html>3").await?["saved"], "new");
        assert_eq!(std::fs::read_to_string(place.join("holiday/me.png"))?, "not ours");
        Ok(())
    })
}

#[test]
fn a_save_cut_short_at_any_step_leaves_the_old_version() -> Result<()> {
    isolated("a_save_cut_short_at_any_step_leaves_the_old_version", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1", "Shop", "<html>1").await?["artifact"]["id"].clone();
        let folder = folder(&w, &id);
        // After the copy, and after the new file, but before the record
        std::fs::copy(folder.join("Shop.html"), folder.join("versions/1.html"))?;
        assert_eq!(w.text(&id, None).await?, "<html>1");
        std::fs::write(folder.join("Shop.html"), "<html>2")?;
        assert_eq!(w.text(&id, None).await?, "<html>1");
        assert_eq!(w.page(OWNER, &chat, "m2", "Shop", "<html>2").await?["artifact"]["version"], 2);
        assert_eq!((w.text(&id, None).await?, w.text(&id, Some(1)).await?), ("<html>2".into(), "<html>1".into()));
        // A first save that never became visible is not in the list, and is removed after a day
        let part = root(&w).join(".part-1");
        std::fs::create_dir_all(part.join("versions"))?;
        std::fs::write(part.join("Half.html"), "<ht")?;
        assert_eq!(w.list(OWNER, json!({})).await?.len(), 1);
        w.page(OWNER, &chat, "m3", "Other", "<html>").await?;
        assert!(part.exists());
        #[cfg(unix)]
        {
            std::fs::File::open(&part)?.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 60 * 60))?;
            w.page(OWNER, &chat, "m4", "Third", "<html>").await?;
            assert!(!part.exists());
        }
        Ok(())
    })
}

/// Saves versions until it is killed; prints a line for each one the Engine confirmed
#[test]
#[ignore = "the process that the next test kills"]
fn saves_until_killed() -> Result<()> {
    if std::env::var(CHILD).as_deref() != Ok("saves_until_killed") {
        return Ok(());
    }
    tokio::runtime::Runtime::new()?.block_on(async {
        let w = World::new().await?;
        let chat = w.chat(OWNER, None).await?;
        for n in 0.. {
            let text = format!("{n}:").repeat(200_000);
            w.page(OWNER, &chat, &format!("k{n}"), "Shop", &text).await?;
            println!("\n:{n}");
        }
        Ok(())
    })
}

#[test]
fn a_killed_process_leaves_a_whole_version() -> Result<()> {
    let test = "a_killed_process_leaves_a_whole_version";
    if std::env::var(CHILD).as_deref() == Ok(test) {
        return isolated(test, |w| async move {
            let confirmed: i64 = std::env::var("CONFIRMED")?.parse()?;
            for item in w.list(OWNER, json!({})).await? {
                let text = w.text(&item["id"], None).await?;
                let n: i64 = text.split(':').next().context("number")?.parse()?;
                assert!(text == format!("{n}:").repeat(200_000) && n >= confirmed, "{n} of {confirmed}");
                for version in w.ok(OWNER, "artifacts.get", json!({ "id": item["id"], "content": false })).await?["versions"].as_array().context("versions")? {
                    let text = w.text(&item["id"], version["number"].as_u64().map(|n| n as u32)).await?;
                    let n = text.split(':').next().context("number")?;
                    assert_eq!(text, format!("{n}:").repeat(200_000));
                }
            }
            Ok(())
        });
    }
    let mut saved = 0;
    for round in 0..20 {
        let home = tempfile::tempdir()?;
        let mut running = child("saves_until_killed", home.path())?.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        std::thread::sleep(std::time::Duration::from_millis(500 + round * 37));
        running.kill()?;
        let out = String::from_utf8_lossy(&running.wait_with_output()?.stdout).to_string();
        let confirmed = out.lines().filter_map(|line| line.strip_prefix(':')?.parse::<i64>().ok()).max().unwrap_or(-1);
        saved += confirmed + 1;
        let check = child(test, home.path())?.env("CONFIRMED", confirmed.to_string()).output()?;
        assert!(check.status.success(), "{} {}", String::from_utf8_lossy(&check.stdout), String::from_utf8_lossy(&check.stderr));
    }
    println!("20 processes killed after {saved} confirmed saves");
    assert!(saved > 0);
    Ok(())
}

#[test]
fn versions_over_the_limit_go_and_the_newest_never() -> Result<()> {
    isolated("versions_over_the_limit_go_and_the_newest_never", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let mut id = Value::Null;
        for (keep, from, until, kept) in [(2, 1, 5, 2), (1, 6, 7, 1), (0, 8, 32, 26)] {
            w.ok(OWNER, "config.set", json!({ "section": "artifacts", "patch": { "keep_versions": keep } })).await?;
            for n in from..=until {
                id = w.page(OWNER, &chat, &format!("k{n}"), "Shop", &format!("<html>{n}")).await?["artifact"]["id"].clone();
            }
            let got = w.ok(OWNER, "artifacts.get", json!({ "id": id })).await?;
            assert_eq!((got["text"].as_str(), got["versions"].as_array().map(Vec::len)), (Some(format!("<html>{until}").as_str()), Some(kept)));
            assert_eq!(folders(&folder(&w, &id).join("versions")).len(), kept - 1);
        }
        w.ok(OWNER, "config.set", json!({ "section": "artifacts", "patch": { "max_file_mb": 1 } })).await?;
        assert_eq!(w.no(OWNER, "artifacts.save", page(&chat, "big", "Shop", &"x".repeat(1024 * 1024 + 1))).await?, "too_large");
        assert_eq!(w.no(OWNER, "config.set", json!({ "section": "artifacts", "patch": { "max_file_mb": 0 } })).await?, "invalid_params");
        Ok(())
    })
}

#[test]
fn a_wrong_guess_is_made_an_item_of_its_own() -> Result<()> {
    isolated("a_wrong_guess_is_made_an_item_of_its_own", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1", "Page", "<html>shop").await?["artifact"]["id"].clone();
        assert_eq!(w.no(OWNER, "artifacts.separate", json!({ "id": id, "version": 1 })).await?, "invalid_params");
        w.page(OWNER, &chat, "m2", "Page", "<html>game").await?;
        let done = w.ok(OWNER, "artifacts.separate", json!({ "id": id, "version": 2 })).await?;
        let own = &done["artifact"]["id"];
        assert!(own != &id && done["from"]["id"] == id && done["from"]["version"] == 1, "{done}");
        assert_eq!((w.text(own, None).await?, w.text(&id, None).await?), ("<html>game".into(), "<html>shop".into()));
        // Repeated saves still find their items, and the number of the version is free again
        assert_eq!(w.page(OWNER, &chat, "m2", "Page", "<html>game").await?["artifact"]["id"], *own);
        assert_eq!(w.page(OWNER, &chat, "m1", "Page", "<html>shop").await?["artifact"]["id"], id);
        let mut third = page(&chat, "m3", "Page", "<html>shop 2");
        third["id"] = id.clone();
        assert_eq!(w.ok(OWNER, "artifacts.save", third).await?["artifact"]["version"], 2);
        assert_eq!((w.text(&id, None).await?, w.text(&id, Some(1)).await?), ("<html>shop 2".into(), "<html>shop".into()));
        // An old version, with the newer ones left where they are
        let old = w.ok(OWNER, "artifacts.separate", json!({ "id": id, "version": 1 })).await?;
        assert_eq!((w.text(&old["artifact"]["id"], None).await?, w.text(&id, None).await?), ("<html>shop".into(), "<html>shop 2".into()));
        assert_eq!(w.no(OWNER, "artifacts.get", json!({ "id": id, "version": 1 })).await?, "artifact_not_found");
        assert_eq!(w.list(OWNER, json!({})).await?.len(), 3);
        Ok(())
    })
}

#[test]
fn a_list_is_filtered_searched_and_read_in_pages() -> Result<()> {
    isolated("a_list_is_filtered_searched_and_read_in_pages", |w| async move {
        let project = Projects::shared().create("u_owner", "Alpha", None)?.project.id;
        let (chat, own) = (w.chat(OWNER, Some(&project)).await?, w.chat(OWNER, None).await?);
        for n in 0..7 {
            w.page(OWNER, &chat, &format!("k{n}"), &format!("Page {n}"), "<html>").await?;
        }
        let mut report = page(&own, "r", "तिमाही REPORT", "# x");
        (report["type"], report["extension"]) = (json!("document"), json!("md"));
        let report = w.ok(OWNER, "artifacts.save", report).await?["artifact"]["id"].clone();
        w.ok(OWNER, "artifacts.update", json!({ "id": report, "starred": true })).await?;
        for (filter, count) in [(json!({}), 8), (json!({ "project_id": project }), 7), (json!({ "personal": true }), 1), (json!({ "type": "document" }), 1), (json!({ "starred": true }), 1),
            (json!({ "starred": false }), 7), (json!({ "pinned": true }), 0), (json!({ "query": "report" }), 1), (json!({ "query": "तिमाही" }), 1), (json!({ "query": "page" }), 7), (json!({ "project_id": "unknown" }), 0)] {
            assert_eq!(w.list(OWNER, filter.clone()).await?.len(), count, "{filter}");
        }
        let mut titles = Vec::new();
        let mut after = Value::Null;
        loop {
            let page = w.ok(OWNER, "artifacts.list", json!({ "limit": 3, "after": after })).await?;
            titles.extend(page["artifacts"].as_array().context("page")?.iter().map(|i| i["title"].as_str().unwrap_or_default().to_string()));
            if titles.len() == 3 {
                w.page(OWNER, &chat, "between", "Between", "<html>").await?;
            }
            after = page["next"].clone();
            if after.is_null() {
                break;
            }
        }
        assert_eq!(titles, ["तिमाही REPORT", "Page 6", "Page 5", "Page 4", "Page 3", "Page 2", "Page 1", "Page 0"]);
        Ok(())
    })
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_is_an_error_and_changes_nothing() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    isolated("a_folder_that_cannot_be_written_is_an_error_and_changes_nothing", |w| async move {
        let place = root(&w);
        let rights = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1", "Shop", "<html>1").await?["artifact"]["id"].clone();
        rights(&place, 0o555)?;
        rights(&folder(&w, &id), 0o555)?;
        for new in [page(&chat, "m2", "Shop", "<html>2"), page(&chat, "m3", "Other", "<html>3")] {
            assert_eq!(w.no(OWNER, "artifacts.save", new).await?, "os_permission_denied");
        }
        assert_eq!(w.no(OWNER, "artifacts.delete", json!({ "id": id })).await?, "os_permission_denied");
        assert_eq!((w.list(OWNER, json!({})).await?.len(), w.text(&id, None).await?), (1, "<html>1".into()));
        rights(&place, 0o755)?;
        rights(&folder(&w, &id), 0o755)?;
        assert_eq!(w.page(OWNER, &chat, "m2", "Shop", "<html>2").await?["saved"], "version");
        Ok(())
    })
}

/// As an editor holds the document it shows: others may read the file, not replace or remove it
#[cfg(windows)]
#[test]
fn a_file_another_program_holds_open_is_an_error_and_loses_nothing() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    isolated("a_file_another_program_holds_open_is_an_error_and_loses_nothing", |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let id = w.page(OWNER, &chat, "m1", "Shop", "<html>1").await?["artifact"]["id"].clone();
        let hold = || std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(folder(&w, &id).join("Shop.html"));
        let held = hold()?;
        assert_eq!(w.no(OWNER, "artifacts.save", page(&chat, "m2", "Shop", "<html>2")).await?, "os_permission_denied");
        assert_eq!((w.list(OWNER, json!({})).await?.len(), w.text(&id, None).await?), (1, "<html>1".into()));
        drop(held);
        assert_eq!(w.page(OWNER, &chat, "m2", "Shop", "<html>2").await?["saved"], "version");
        assert_eq!(w.text(&id, Some(1)).await?, "<html>1");
        // An item with an open file stays whole, and goes when the file is free
        let held = hold()?;
        assert_eq!(w.no(OWNER, "artifacts.delete", json!({ "id": id })).await?, "os_permission_denied");
        assert_eq!((w.text(&id, None).await?, w.text(&id, Some(1)).await?), ("<html>2".into(), "<html>1".into()));
        drop(held);
        w.ok(OWNER, "artifacts.delete", json!({ "id": id })).await?;
        assert_eq!(folders(&root(&w)), Vec::<String>::new());
        Ok(())
    })
}

/// `CLUAIZ_SMALL_DISK` is a folder on a file system of 4 MB (`mount -t tmpfs -o size=4m`)
#[test]
#[ignore = "needs a mounted small disk"]
fn a_full_disk_is_an_error_and_keeps_the_old_version() -> Result<()> {
    let test = "a_full_disk_is_an_error_and_keeps_the_old_version";
    if std::env::var(CHILD).as_deref() != Ok(test) {
        let home = tempfile::tempdir_in(std::env::var("CLUAIZ_SMALL_DISK").context("CLUAIZ_SMALL_DISK")?)?;
        let reply = child(test, home.path())?.output()?;
        assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        return Ok(());
    }
    isolated(test, |w| async move {
        let chat = w.chat(OWNER, None).await?;
        let first = "1".repeat(1_500_000);
        let id = w.page(OWNER, &chat, "m1", "Shop", &first).await?["artifact"]["id"].clone();
        for new in [page(&chat, "m2", "Shop", &"2".repeat(1_500_000)), page(&chat, "m3", "Other", &"3".repeat(3_000_000))] {
            assert_eq!(w.no(OWNER, "artifacts.save", new).await?, "filesystem_error");
            assert!(w.text(&id, None).await? == first && w.list(OWNER, json!({})).await?.len() == 1);
        }
        assert_eq!(folders(&root(&w)), [id.as_str().context("id")?]);
        Ok(())
    })
}

/// Lists 2,000 items in 20 projects. `CLUAIZ_COLD` is a command that empties the file cache.
#[test]
#[ignore = "a measurement"]
fn speed_of_a_large_list() -> Result<()> {
    isolated("speed_of_a_large_list", |w| async move {
        let count: usize = std::env::var("CLUAIZ_ITEMS").ok().and_then(|n| n.parse().ok()).unwrap_or(2000);
        let mut chats = Vec::new();
        for n in 0..20 {
            let project = Projects::shared().create("u_owner", &format!("Project {n}"), None)?.project.id;
            chats.push(w.chat(OWNER, Some(&project)).await?);
        }
        let text = "<p>text</p>".repeat(400);
        for n in 0..count {
            let last = std::time::Instant::now();
            w.page(OWNER, &chats[n % 20], &format!("k{n}"), &format!("Page {n}"), &text).await?;
            if n + 1 == count {
                println!("::save with {n} items: {:.1} ms", last.elapsed().as_secs_f64() * 1000.0);
            }
        }
        let time = async |label: &str, method: &str, params: Value, cold: bool| -> Result<()> {
            let mut times = Vec::new();
            for _ in 0..if cold { 5 } else { 20 } {
                if let (true, Ok(command)) = (cold, std::env::var("CLUAIZ_COLD")) {
                    anyhow::ensure!(Command::new("sh").args(["-c", &command]).status()?.success());
                }
                let start = std::time::Instant::now();
                w.ok(OWNER, method, params.clone()).await?;
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            println!("::{label}: median {:.1} ms, slowest {:.1} ms", times[times.len() / 2], times[times.len() - 1]);
            Ok(())
        };
        let id = w.list(OWNER, json!({})).await?[0]["id"].clone();
        if std::env::var("CLUAIZ_COLD").is_ok() {
            time("list, cold", "artifacts.list", json!({}), true).await?;
        }
        time("list, warm", "artifacts.list", json!({}), false).await?;
        time("search, warm", "artifacts.list", json!({ "query": "page 19" }), false).await?;
        time("get, warm", "artifacts.get", json!({ "id": id }), false).await?;
        Ok(())
    })
}
