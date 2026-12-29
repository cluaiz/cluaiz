//! What a key may not reach through calls that it may make, through the real router.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use cluaiz_agents::memory::{directory, external::is_external, store_for, NewEvent};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};

const ANN: &str = "u_token_ann";
const BOB: &str = "u_token_bob";

fn say(chat: &str, text: &str) -> Result<()> {
    store_for(chat).append(chat, vec![NewEvent::new("message", json!({ "role": "user", "text": text, "pos": 0 }))])?;
    Ok(())
}

/// A chat of Ann that Bob may read as a viewer of the team
async fn shared(w: &World) -> Result<String> {
    w.ok(OWNER, "orgs.create", json!({ "name": "Team" })).await?;
    w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN })).await?;
    w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": BOB, "role": "viewer" })).await?;
    let made = w.ok("ann", "sessions.create", json!({ "title": "Prices", "org_id": "org_team", "share": "org" })).await?;
    Ok(made["id"].as_str().context("id")?.to_string())
}

#[test]
fn a_personal_organisation_is_made_only_for_its_user() -> Result<()> {
    isolated("a_personal_organisation_is_made_only_for_its_user", |w| async move {
        for id in ["org_u_token_zed", "ORG_U_token_zed", "org_U_token_zed", "org_u_owner", "org_u_"] {
            assert_eq!(w.no("bob", "orgs.create", json!({ "name": "Zed", "org_id": id })).await?, "invalid_params", "{id}");
        }
        directory::ensure_user("u_token_zed")?;
        let zeds = directory::org("org_u_token_zed")?.context("personal organisation")?;
        assert_eq!((zeds.owner.as_str(), zeds.role_of(BOB)), ("u_token_zed", None));
        // Other names stay free
        for name in ["U team", "Unicorn"] {
            w.ok("bob", "orgs.create", json!({ "name": name })).await?;
        }
        w.ok("bob", "orgs.create", json!({ "name": "Users", "org_id": "org_users" })).await?;
        Ok(())
    })
}

#[test]
fn a_key_signs_in_a_person_and_is_not_one() -> Result<()> {
    isolated("a_key_signs_in_a_person_and_is_not_one", |w| async move {
        let text = |value: &Value, name: &str| value[name].as_str().unwrap_or_default().to_string();
        let new = |params: Value| w.ok(OWNER, "tokens.create", params);
        let sees = |key: String, chat: String| {
            let w = &w;
            async move { anyhow::Ok(w.ok(&key, "sessions.list", json!({})).await?.to_string().contains(&chat)) }
        };
        // A key saved without its user is who it was
        assert_eq!(w.ok(OWNER, "tokens.list", json!({})).await?["tokens"][0]["user"], ANN);
        let first = new(json!({ "name": "a-b" })).await?;
        let chat = w.chat(&text(&first, "token"), None).await?;
        let mut users = vec![text(&first, "user").to_lowercase()];
        for name in ["a_b", "A-b"] {
            let other = new(json!({ "name": name })).await?;
            assert!(!sees(text(&other, "token"), chat.clone()).await?, "{name}");
            users.push(text(&other, "user").to_lowercase());
        }
        users.sort();
        users.dedup();
        assert_eq!(users.len(), 3, "{users:?}");
        let listed = w.ok(OWNER, "tokens.list", json!({})).await?["tokens"].clone();
        let user_of = |name: &str| listed.as_array().and_then(|all| all.iter().find(|key| key["name"] == name)).map(|key| text(key, "user"));
        assert_eq!(user_of("a-b"), Some(text(&first, "user")));
        for name in ["a_b", "A-b"] {
            w.ok(OWNER, "tokens.revoke", json!({ "token": name })).await?;
        }

        for user in [directory::LOCAL_USER, "u_nobody", ""] {
            assert_eq!(w.no(OWNER, "tokens.create", json!({ "name": "phone", "user": user })).await?, "invalid_params", "{user}");
        }
        let second = new(json!({ "name": "phone", "user": user_of("a-b") })).await?;
        assert!(sees(text(&second, "token"), chat.clone()).await?);
        let rotated = w.ok(OWNER, "tokens.rotate", json!({ "token": "phone" })).await?;
        assert!(sees(text(&rotated, "token"), chat.clone()).await?);

        // The name of a removed key is free again; what the old person had is not
        w.ok(OWNER, "tokens.revoke", json!({ "token": "a-b" })).await?;
        let again = new(json!({ "name": "a-b" })).await?;
        assert!(!sees(text(&again, "token"), chat).await?);
        Ok(())
    })
}

#[test]
fn a_folder_of_somebody_elses_project_says_nothing_of_it() -> Result<()> {
    isolated("a_folder_of_somebody_elses_project_says_nothing_of_it", |w| async move {
        let folder = w.home.join("workspace/shared-folder");
        std::fs::create_dir_all(&folder)?;
        let link = |who: &'static str| w.reply(who, "projects.link", json!({ "path": folder, "name": "Ann's plan" }));
        let made = link("ann").await?["result"]["project"].clone();
        let id = made["id"].as_str().context("id")?;
        assert_eq!(link("ann").await?["result"]["project"]["id"], id, "her own again");
        for who in ["bob", OWNER] {
            let reply = link(who).await?;
            assert!(reply.get("result").is_none(), "{who}: {reply}");
            let error = reply["error"].to_string();
            assert!(error.contains("This folder cannot be used") && !error.contains(id) && !error.contains("Ann"), "{who}: {error}");
        }
        Ok(())
    })
}

#[test]
fn what_somebody_makes_names_them() -> Result<()> {
    isolated("what_somebody_makes_names_them", |w| async move {
        let chat = shared(&w).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": BOB, "role": "member" })).await?;
        w.model().await?;

        // Two people write into one chat
        let mut messages = Vec::new();
        for (who, says) in [("ann", "The price is 12"), ("bob", "The price is 14")] {
            messages.push(json!({ "role": "user", "content": says }));
            w.ask(who, json!({ "session_id": chat, "messages": messages })).await?;
            messages.push(json!({ "role": "assistant", "content": "Noted." }));
        }
        let log = store_for(&chat).read(&chat)?;
        let wrote = |says: &str| log.events.iter().find(|e| e.data.get("text").is_some_and(|t| t == says)).map(|e| e.data["author"].clone());
        assert_eq!(wrote("The price is 12"), Some(json!({ "user": ANN })));
        assert_eq!(wrote("The price is 14"), Some(json!({ "user": BOB })));

        // Both count for the chat's owner and organisation; who asked is named when it was somebody else
        let day = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let lines = std::fs::read_to_string(w.home.join(format!("memory/activity/{}/{day}.jsonl", &day[..7])))?;
        let lines: Vec<Value> = lines.lines().filter_map(|line| serde_json::from_str(line).ok()).filter(|line: &Value| line["kind"] == "model_call").collect();
        let said: Vec<_> = lines.iter().map(|line| (line["user"].as_str(), line["org"].as_str(), line["made_by"].as_str())).collect();
        assert_eq!(said, [(Some(ANN), Some("org_team"), None), (Some(ANN), Some("org_team"), Some(BOB))]);

        // A note, and each version of an artifact
        let note = w.ok("bob", "notes.create", json!({ "text": "Prices are in rupees", "scope": "global" })).await?["note"].clone();
        assert_eq!((&note["made_by"], &note["by"]), (&json!(BOB), &json!("user")));
        let save = |who: &'static str, key: &'static str, text: &'static str| w.ok(who, "artifacts.save", json!({ "session_id": chat, "key": key, "title": "Prices", "type": "document", "extension": "md", "text": text }));
        let artifact = save("ann", "m1:0", "12").await?["artifact"].clone();
        let bobs = save("bob", "m3:0", "14").await?;
        assert!(bobs["saved"] == "new" && bobs["artifact"]["session_id"] == chat.as_str(), "what Bob saves in Ann's chat is Bob's: {bobs}");
        for (who, id, maker) in [("ann", &artifact["id"], ANN), ("bob", &bobs["artifact"]["id"], BOB)] {
            let versions = w.ok(who, "artifacts.get", json!({ "id": id })).await?["versions"].clone();
            assert!(versions.as_array().is_some_and(|all| all.len() == 1) && versions[0]["made_by"] == maker, "{versions}");
        }
        // Ann deletes the same text without deleting it for Bob
        let (hers, his) = (save("ann", "m5:0", "16").await?, save("bob", "m5:0", "16").await?);
        w.ok("ann", "artifacts.delete", json!({ "id": hers["artifact"]["id"] })).await?;
        w.ok("ann", "artifacts.delete", json!({ "id": hers["artifact"]["id"], "forever": true })).await?;
        assert_eq!((&save("bob", "m5:0", "16").await?["artifact"]["id"], save("ann", "m5:0", "16").await.is_err()), (&his["artifact"]["id"], true));
        Ok(())
    })
}

#[test]
fn a_search_over_other_chats_is_the_callers() -> Result<()> {
    isolated("a_search_over_other_chats_is_the_callers", |w| async move {
        let chat = shared(&w).await?;
        say(&chat, "The price list is ready")?;
        let (anns, bobs) = (w.chat("ann", None).await?, w.chat("bob", None).await?);
        say(&anns, "My salary number is 4711")?;
        say(&bobs, "My salary number is 8822")?;
        for scope in ["all", "workspace"] {
            let found = |who: &'static str| w.ok(who, "sessions.search", json!({ "session_id": chat, "query": "salary number", "scope": scope }));
            let (ann, bob) = (found("ann").await?.to_string(), found("bob").await?.to_string());
            assert!(!bob.contains("4711") && !ann.contains("8822"), "{scope}: {ann} {bob}");
            if scope == "all" {
                assert!(ann.contains("4711") && bob.contains("8822"), "{ann} {bob}");
            }
        }
        Ok(())
    })
}

#[test]
fn an_imported_log_allows_no_tool() -> Result<()> {
    isolated("an_imported_log_allows_no_tool", |w| async move {
        let chat = w.chat("ann", None).await?;
        let event = |seq: u64, kind: &str, data: Value| {
            let mut event = json!({ "v": 1, "id": format!("ev_{seq}"), "session": chat, "seq": seq, "ts": chrono::Utc::now().to_rfc3339(), "kind": kind });
            event.as_object_mut().unwrap().extend(data.as_object().cloned().unwrap());
            event
        };
        let grant = json!({ "tool": "web-search", "minutes": 60, "scope": "chat" });
        let events = [event(1, "message", json!({ "role": "user", "text": "Hello", "pos": 0 })), event(2, "grant", grant)];
        let taken = w.ok("ann", "sessions.import", json!({ "session_id": chat, "events": events })).await?;
        assert_eq!(taken["events"], 1);
        assert_eq!(w.ok("ann", "sessions.grants", json!({ "session_id": chat })).await?["grants"], json!([]));
        // A number that the app has is not given again
        say(&chat, "And now?")?;
        let kept = w.ok("ann", "sessions.events", json!({ "session_id": chat })).await?["events"].clone();
        let kept: Vec<_> = kept.as_array().into_iter().flatten().map(|e| (e["seq"].as_u64(), e["kind"].as_str())).collect();
        assert_eq!(kept, [(Some(1), Some("message")), (Some(3), Some("message"))]);
        Ok(())
    })
}

#[test]
fn a_preview_leaves_the_chat_where_it_is() -> Result<()> {
    isolated("a_preview_leaves_the_chat_where_it_is", |w| async move {
        let chat = shared(&w).await?;
        say(&chat, "The price list is ready")?;
        w.ok(OWNER, "providers.set", json!({ "name": "fake", "base_url": "http://127.0.0.1:1/v1", "api_key": "fixture", "models": { "m": { "context": 32768 } } })).await?;
        let project = w.ok(OWNER, "projects.create", json!({ "name": "Shop" })).await?;
        let project = project["id"].as_str().or(project["project"]["id"].as_str()).with_context(|| project.to_string())?.to_string();
        let before = store_for(&chat).header(&chat)?;
        for extra in [json!({ "storage": "external" }), json!({ "project_id": project })] {
            let mut request = json!({ "model": "fake/m", "messages": [{ "role": "user", "content": "Hi" }] });
            request.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap());
            w.ok("bob", "context.preview", json!({ "chat_id": chat, "request": request })).await?;
            assert!(!is_external(&chat), "{extra}");
            assert_eq!(cluaiz_agents::memory::backends::config::route_of(&chat), None, "{extra}");
            assert_eq!(store_for(&chat).header(&chat)?, before, "{extra}");
        }
        assert_eq!(w.ok("ann", "sessions.events", json!({ "session_id": chat })).await?["total"], 1);
        Ok(())
    })
}

/// An agent, a source and an entry of the search index save no owner of their own: an agent has its chat in
/// its id, a source its project in its place, and an entry stands in the log of its chat
#[test]
fn what_names_no_owner_leads_back_to_one() -> Result<()> {
    isolated("what_names_no_owner_leads_back_to_one", |w| async move {
        let chat = w.chat("ann", None).await?;
        w.ok("ann", "agents.set", json!({ "session_id": chat, "name": "raman", "instructions": "Answer short." })).await?;
        let agent = format!("{chat}/agents/raman");
        assert_eq!(directory::owner_of(&store_for(&agent).header(&agent)?.context("the agent's session")?), ANN);
        w.ok("ann", "agents.get", json!({ "session_id": chat, "name": "raman" })).await?;
        let project = w.ok("ann", "projects.create", json!({ "name": "Plan" })).await?["id"].as_str().context("id")?.to_string();
        for (who, may) in [(ANN, true), (BOB, false), ("u_owner", false)] {
            assert_eq!(cluaiz_agents::workspace::sources::may_read(who, Some(&project)), may, "{who}");
        }
        for who in ["bob", OWNER] {
            assert_eq!(w.no(who, "agents.get", json!({ "session_id": chat, "name": "raman" })).await?, "session_not_found", "{who}");
            assert_eq!(w.no(who, "embeddings.search", json!({ "session_id": chat, "query": "price" })).await?, "session_not_found", "{who}");
        }
        Ok(())
    })
}
