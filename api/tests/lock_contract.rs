//! What a user has locked is closed by every way in, to the user too until the PIN was given.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};

const ANN: &str = "u_token_ann";
const BOB: &str = "u_token_bob";

fn text(value: &Value, name: &str) -> Result<String> {
    Ok(value[name].as_str().with_context(|| format!("{name} in {value}"))?.to_string())
}

async fn open(w: &World, who: &str, thing: &str) -> Result<()> {
    w.ok(who, "lock.open", json!({ "thing": thing, "secret": "4821" })).await.map(|_| ())
}

#[test]
fn a_locked_chat_is_refused_everywhere_until_its_pin_is_given() -> Result<()> {
    isolated("a_locked_chat_is_refused_everywhere_until_its_pin_is_given", |w| async move {
        w.model().await?;
        let chat = w.chat(OWNER, None).await?;
        let thing = format!("chat:{chat}");
        w.ok(OWNER, "sessions.set_header", json!({ "session_id": chat, "title": "The secret plan" })).await?;
        w.ask(OWNER, json!({ "session_id": chat, "messages": [{ "role": "user", "content": "The blue heron stands in the river" }] })).await?;
        assert_eq!(w.no(OWNER, "lock.add", json!({ "thing": thing })).await?, "no_pin");
        w.ok(OWNER, "lock.set_up", json!({ "kind": "pin", "secret": "4821" })).await?;
        w.ok(OWNER, "lock.add", json!({ "thing": thing })).await?;

        let calls = [
            ("sessions.header", json!({ "session_id": chat })), ("sessions.page", json!({ "session_id": chat })), ("sessions.messages", json!({ "session_id": chat })),
            ("sessions.export", json!({ "session_id": chat })), ("sessions.search", json!({ "session_id": chat, "query": "heron" })),
            ("sessions.set_header", json!({ "session_id": chat, "title": "Renamed" })), ("sessions.delete", json!({ "session_id": chat })),
            ("context.report", json!({ "chat_id": chat, "request_id": "chatcmpl-1" })), ("chat.tools", json!({ "chat_id": chat })),
        ];
        for (method, params) in &calls {
            let reply = w.reply(OWNER, method, params.clone()).await?;
            assert_eq!((&reply["error"]["data"]["type"], &reply["error"]["data"]["thing"]), (&json!("locked"), &json!(thing)), "{method}: {reply}");
        }
        let refused = w.ask(OWNER, json!({ "session_id": chat, "messages": [{ "role": "user", "content": "Go on" }] })).await;
        assert!(refused.is_err_and(|error| error.to_string().contains("\"locked\"")));

        // The list shows that it is there, no list, search or file tells what it is
        let list = w.ok(OWNER, "sessions.list", json!({})).await?;
        assert_eq!((list["sessions"][0]["locked"].clone(), list["sessions"][0]["id"].clone()), (json!(true), json!(chat)));
        assert!(!list.to_string().contains("secret plan"), "{list}");
        let other = w.chat(OWNER, None).await?;
        let found = json!({ "session_id": other, "query": "heron", "scope": "all" });
        assert!(!w.ok(OWNER, "sessions.search", found.clone()).await?.to_string().contains("blue heron"));
        let events = w.home.join("memory/sessions").join(&chat).join("session.json");
        assert!(events.is_file());
        for path in [events, w.home.join("config/locks.json")] {
            for method in ["fs.read", "fs.delete"] { assert_eq!(w.no(OWNER, method, json!({ "path": path })).await?, "forbidden", "{method} {}", path.display()); }
        }

        assert_eq!(w.no(OWNER, "lock.open", json!({ "thing": thing, "secret": "1111" })).await?, "wrong_pin");
        open(&w, OWNER, &thing).await?;
        assert_eq!(text(&w.ok(OWNER, "sessions.header", json!({ "session_id": chat })).await?, "title")?, "The secret plan");
        w.ask(OWNER, json!({ "session_id": chat, "messages": [{ "role": "user", "content": "Go on" }] })).await?;
        assert!(!w.ok(OWNER, "sessions.search", found).await?.to_string().contains("blue heron"), "nothing of it goes to a chat without the lock");

        w.ok(OWNER, "lock.close", json!({})).await?;
        assert_eq!(w.no(OWNER, "sessions.header", json!({ "session_id": chat })).await?, "locked");
        w.ok(OWNER, "lock.delete", json!({ "thing": thing, "secret": "4821" })).await?;
        w.ok(OWNER, "sessions.delete", json!({ "session_id": chat })).await?;
        Ok(())
    })
}

#[test]
fn a_locked_project_closes_its_files_and_chats_to_the_others_in_it_too() -> Result<()> {
    isolated("a_locked_project_closes_its_files_and_chats_to_the_others_in_it_too", |w| async move {
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        for user in [ANN, BOB] { w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": user })).await?; }
        w.ok("ann", "users.switch", json!({ "org_id": "org_team" })).await?;
        let project = w.ok("ann", "projects.create", json!({ "name": "Birds" })).await?;
        let (id, folder) = (text(&project, "id")?, text(&project, "work_dir")?);
        let thing = format!("project:{id}");
        w.ok("ann", "projects.update", json!({ "id": id, "revision": 1, "share": "org" })).await?;
        let chat = w.chat("ann", Some(&id)).await?;
        let file = std::path::Path::new(&folder).join("plan.txt");
        w.ok("ann", "fs.write", json!({ "path": file, "text": "The secret plan" })).await?;
        w.ok("bob", "projects.get", json!({ "id": id })).await?;
        w.ok("bob", "fs.read", json!({ "path": file })).await?;
        assert_eq!(w.no("bob", "lock.add", json!({ "thing": thing })).await?, "forbidden", "only its owner locks it, a PIN changes nothing");
        for who in ["ann", "bob"] { w.ok(who, "lock.set_up", json!({ "kind": "pin", "secret": "4821" })).await?; }
        assert_eq!(w.no("bob", "lock.add", json!({ "thing": thing })).await?, "forbidden", "only its owner locks it");

        w.ok("ann", "lock.add", json!({ "thing": thing })).await?;
        for who in ["ann", "bob", OWNER] {
            for (method, params) in [("projects.get", json!({ "id": id })), ("projects.update", json!({ "id": id, "revision": 2, "name": "Mine" })), ("projects.unlink", json!({ "id": id }))] {
                assert_eq!(w.no(who, method, params).await?, "locked", "{who} {method}");
            }
            assert_eq!(w.no(who, "fs.read", json!({ "path": file })).await?, "forbidden", "{who}");
            assert_eq!(w.no(who, "fs.delete", json!({ "path": folder })).await?, "forbidden", "{who}");
            let list = w.ok(who, "projects.list", json!({})).await?;
            assert!(list["projects"][0]["locked"] == json!(true) && !list.to_string().contains("Birds"), "{who}: {list}");
            assert!(!w.ok(who, "sessions.list", json!({})).await?.to_string().contains(&chat), "{who}");
        }
        open(&w, "ann", &thing).await?;
        w.ok("ann", "fs.read", json!({ "path": file })).await?;
        w.ok("ann", "sessions.header", json!({ "session_id": chat })).await?;
        for who in ["bob", OWNER] {
            assert_eq!(w.no(who, "projects.get", json!({ "id": id })).await?, "locked", "{who}: open for her, not for others");
            assert_eq!(w.no(who, "fs.read", json!({ "path": file })).await?, "forbidden", "{who}");
            assert_eq!(w.no(who, "lock.open", json!({ "thing": thing, "secret": "4821" })).await.unwrap_or_default(), if who == "bob" { "not_locked" } else { "no_pin" });
        }

        // She leaves: the lock is the organisation owner's, who has a PIN
        w.ok(OWNER, "lock.set_up", json!({ "kind": "pin", "secret": "4821" })).await?;
        w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": ANN })).await?;
        open(&w, OWNER, &thing).await?;
        w.ok(OWNER, "projects.get", json!({ "id": id })).await?;
        assert_eq!(w.no("bob", "projects.get", json!({ "id": id })).await?, "locked");
        Ok(())
    })
}

#[test]
fn a_locked_organisation_is_closed_to_who_locked_it_and_kept_by_its_owner() -> Result<()> {
    isolated("a_locked_organisation_is_closed_to_who_locked_it_and_kept_by_its_owner", |w| async move {
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN, "role": "admin" })).await?;
        w.ok(OWNER, "users.switch", json!({ "org_id": "org_team" })).await?;
        let chat = w.chat(OWNER, None).await?;
        w.ok(OWNER, "lock.set_up", json!({ "kind": "pattern", "secret": "14789" })).await?;
        assert_eq!(w.no(OWNER, "lock.add", json!({ "thing": "org:org_u_owner" })).await?, "invalid_params");
        w.ok(OWNER, "lock.add", json!({ "thing": "org:org_team" })).await?;
        for (method, params) in [
            ("orgs.get", json!({ "org_id": "org_team" })), ("orgs.update", json!({ "org_id": "org_team", "name": "Mine" })), ("orgs.delete", json!({ "org_id": "org_team" })),
            ("sessions.header", json!({ "session_id": chat })), ("projects.get", json!({ "id": "org_team" })),
        ] {
            let refused = w.no(OWNER, method, params).await?;
            assert!(refused == "locked" || method == "projects.get" && refused == "project_not_found", "{method}: {refused}");
        }
        let orgs = w.ok(OWNER, "orgs.list", json!({})).await?;
        let team = orgs["orgs"].as_array().context("orgs")?.iter().find(|org| org["id"] == "org_team").context("the locked one is in the list")?;
        assert!(team["locked"] == json!(true) && team["members"] == json!([]), "{team}");
        assert_eq!(w.ok(OWNER, "sessions.list", json!({})).await?["sessions"], json!([]));

        // Ann works on, and changes all but its name and that it is there
        w.ok("ann", "orgs.update", json!({ "org_id": "org_team", "about": "We watch birds" })).await?;
        for (method, params) in [("orgs.update", json!({ "org_id": "org_team", "name": "Mine" })), ("orgs.delete", json!({ "org_id": "org_team" }))] {
            assert_eq!(w.no("ann", method, params).await?, "locked", "{method}");
        }
        w.ok(OWNER, "lock.turn_off", json!({ "secret": "14789" })).await?;
        w.ok("ann", "orgs.update", json!({ "org_id": "org_team", "name": "Birds" })).await?;
        assert_eq!(w.ok(OWNER, "lock.status", json!({})).await?["kind"], Value::Null);
        Ok(())
    })
}
