//! Whose notes and projects a caller reaches, through the real router: Ann and Bob are two API keys.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};

const ANN: &str = "u_token_ann";
const BOB: &str = "u_token_bob";

fn id(value: &Value) -> Result<String> {
    Ok(value["id"].as_str().context("id")?.to_string())
}

async fn note(w: &World, who: &str, params: Value) -> Result<String> {
    id(&w.ok(who, "notes.create", params).await?["note"])
}

async fn texts(w: &World, who: &str, params: Value) -> Result<Vec<String>> {
    let notes = w.ok(who, "notes.list", params).await?["notes"].clone();
    Ok(notes.as_array().context("notes")?.iter().filter_map(|n| n["text"].as_str().map(str::to_string)).collect())
}

#[test]
fn a_note_is_only_for_who_made_it() -> Result<()> {
    isolated("a_note_is_only_for_who_made_it", |w| async move {
        let ann = note(&w, "ann", json!({ "text": "Ann likes green tea", "scope": "global", "pinned": true })).await?;
        let own = note(&w, OWNER, json!({ "text": "The safe number is 4711", "scope": "global", "pinned": true })).await?;
        assert_eq!(texts(&w, "ann", json!({})).await?, ["Ann likes green tea"]);
        assert_eq!(texts(&w, OWNER, json!({})).await?, ["The safe number is 4711"]);
        assert!(texts(&w, "bob", json!({})).await?.is_empty());
        // Nobody else changes it or learns of it
        for (who, id) in [("bob", &ann), (OWNER, &ann), ("ann", &own)] {
            for method in ["notes.confirm", "notes.invalidate", "notes.move"] {
                assert_eq!(w.no(who, method, json!({ "id": id })).await?, "note_not_found", "{who} {method}");
            }
            assert_eq!(w.no(who, "notes.pin", json!({ "id": id, "pinned": false })).await?, "note_not_found", "{who}");
            assert_eq!(w.no(who, "notes.create", json!({ "text": "Changed", "scope": "global", "replaces": id })).await?, "note_not_found", "{who}");
        }
        let similar = w.ok("bob", "notes.create", json!({ "text": "Bob likes green tea too", "scope": "global" })).await?["similar"].clone();
        assert_eq!(similar, json!([]), "a note of Ann is not shown to Bob");
        // Its maker changes it
        assert_eq!(w.ok("ann", "notes.pin", json!({ "id": ann, "pinned": true })).await?["note"]["pinned"], true);

        // The model is told only the notes of who asks
        let sent = w.model().await?;
        for (who, told, others) in [("ann", "green tea", "4711"), ("bob", "Say", "4711"), (OWNER, "4711", "green tea")] {
            let chat = w.chat(who, None).await?;
            w.ask(who, json!({ "session_id": chat, "messages": [{ "role": "user", "content": "Say what you know of the tea and the safe number" }] })).await?;
            let body = sent.lock().unwrap().pop().context("nothing was sent")?;
            assert!(body.contains(told) && !body.contains(others) && (who != "bob" || !body.contains("Ann likes")), "{who}: {body}");
        }
        Ok(())
    })
}

#[test]
fn the_notes_of_an_app_stay_with_its_key() -> Result<()> {
    isolated("the_notes_of_an_app_stay_with_its_key", |w| async move {
        // One app, one key, two visitors, and chat ids of its own
        for user in ["visitor-1", "visitor-2"] {
            note(&w, "ann", json!({ "text": format!("Order of {user}"), "scope": "global", "user": user })).await?;
        }
        note(&w, "ann", json!({ "text": "Asked for a refund", "scope": "chat", "chat_id": "shop-42" })).await?;
        assert_eq!(texts(&w, "ann", json!({ "user": "visitor-1" })).await?, ["Order of visitor-1"]);
        assert_eq!(texts(&w, "ann", json!({})).await?.len(), 3);
        for who in ["bob", OWNER] {
            assert!(texts(&w, who, json!({ "user": "visitor-1" })).await?.is_empty(), "{who}");
        }
        let sent = w.model().await?;
        let ask = |who: &'static str| w.ask(who, json!({ "user": "visitor-1", "storage": "none", "messages": [{ "role": "user", "content": "What was the order of visitor-1?" }] }));
        ask("ann").await?;
        ask("bob").await?;
        let sent = sent.lock().unwrap().clone();
        assert!(sent[0].contains("Order of visitor-1") && !sent[0].contains("Order of visitor-2"), "{}", sent[0]);
        assert!(!sent[1].contains("Order of visitor"), "{}", sent[1]);
        Ok(())
    })
}

#[test]
fn a_note_of_a_chat_is_for_who_may_open_the_chat() -> Result<()> {
    isolated("a_note_of_a_chat_is_for_who_may_open_the_chat", |w| async move {
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN })).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": BOB, "role": "viewer" })).await?;
        let own = w.chat("ann", None).await?;
        let shared = id(&w.ok("ann", "sessions.create", json!({ "title": "Prices", "org_id": "org_team", "share": "org" })).await?)?;
        note(&w, "ann", json!({ "text": "Only mine", "scope": "chat", "chat_id": own })).await?;
        let team = note(&w, "ann", json!({ "text": "For the team", "scope": "chat", "chat_id": shared })).await?;
        assert_eq!(texts(&w, "bob", json!({})).await?, ["For the team"]);
        // A viewer reads
        assert_eq!(w.no("bob", "notes.invalidate", json!({ "id": team })).await?, "note_not_found");
        assert_eq!(w.no("bob", "notes.create", json!({ "text": "Mine too", "scope": "chat", "chat_id": shared })).await?, "forbidden");
        assert_eq!(w.no("bob", "notes.create", json!({ "text": "Mine too", "scope": "chat", "chat_id": own })).await?, "session_not_found");
        Ok(())
    })
}

#[test]
fn a_project_is_for_its_owner_and_organisation() -> Result<()> {
    isolated("a_project_is_for_its_owner_and_organisation", |w| async move {
        let listed = |who: &'static str| {
            let w = &w;
            async move { anyhow::Ok(w.ok(who, "projects.list", json!({})).await?["projects"].as_array().context("projects")?.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect::<Vec<_>>()) }
        };
        let own = id(&w.ok("ann", "projects.create", json!({ "name": "Ann's plan" })).await?)?;
        for who in ["bob", OWNER] {
            assert!(listed(who).await?.is_empty(), "{who}");
            for (method, params) in [("get", json!({ "id": own })), ("open", json!({ "id": own })), ("unlink", json!({ "id": own })), ("update", json!({ "id": own, "revision": 1, "name": "Mine" }))] {
                assert_eq!(w.no(who, &format!("projects.{method}"), params).await?, "project_not_found", "{who} {method}");
            }
        }
        assert_eq!(listed("ann").await?, ["Ann's plan"]);

        // In an organisation: a member changes it, a viewer reads it, its owner and the admins take it out
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        for (user, role) in [(ANN, "member"), (BOB, "viewer")] {
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": user, "role": role })).await?;
        }
        w.ok(OWNER, "users.switch", json!({ "org_id": "org_team" })).await?;
        let team = w.ok(OWNER, "projects.create", json!({ "name": "Team plan" })).await?;
        let team = id(&team)?;
        let revision = w.ok(OWNER, "projects.update", json!({ "id": team, "revision": 1, "share": "org" })).await?["revision"].clone();
        assert_eq!(listed("bob").await?, ["Team plan"]);
        let rename = |who: &'static str| w.reply(who, "projects.update", json!({ "id": team, "revision": revision, "name": "Team plan 2" }));
        assert_eq!(rename("bob").await?["error"]["data"]["type"], "forbidden");
        assert_eq!(rename("ann").await?["result"]["name"], "Team plan 2");
        for who in ["ann", "bob"] {
            assert_eq!(w.no(who, "projects.unlink", json!({ "id": team })).await?, "forbidden", "{who}");
        }
        w.ok(OWNER, "projects.unlink", json!({ "id": team })).await?;

        // The groups of the Work page are each person's own
        w.ok("ann", "projects.set_groups", json!({ "groups": [{ "id": "g1", "name": "Salaries" }] })).await?;
        for (who, groups) in [("ann", json!([{ "id": "g1", "name": "Salaries" }])), ("bob", json!([])), (OWNER, json!([]))] {
            assert_eq!(w.ok(who, "projects.groups", json!({})).await?["groups"], groups, "{who}");
        }
        Ok(())
    })
}

/// In an organisation a project is closed until it is opened, to the people listed or to everybody
#[test]
fn a_project_of_an_organisation_is_closed_until_it_is_opened() -> Result<()> {
    isolated("a_project_of_an_organisation_is_closed_until_it_is_opened", |w| async move {
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        for who in [ANN, BOB] {
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": who })).await?;
        }
        // Ann, a plain member, makes it; the head of the organisation always reaches it
        w.ok("ann", "users.switch", json!({ "org_id": "org_team" })).await?;
        let made = w.ok("ann", "projects.create", json!({ "name": "Client A" })).await?;
        assert_eq!(made["share"], "owner", "{made}");
        let project = id(&made)?;
        let change = |who: &'static str, revision: u64, mut with: Value| {
            (with["id"], with["revision"]) = (json!(project), json!(revision));
            w.reply(who, "projects.update", with)
        };
        let closed = || async {
            assert_eq!(w.ok("bob", "projects.list", json!({})).await?["projects"], json!([]));
            for (method, params) in [("projects.get", json!({ "id": project })), ("projects.open", json!({ "id": project })), ("sessions.create", json!({ "project_id": project })), ("projects.update", json!({ "id": project, "revision": 1, "share": "org" }))] {
                assert_eq!(w.no("bob", method, params).await?, "project_not_found", "{method}");
            }
            anyhow::Ok(())
        };
        closed().await?;
        assert_eq!(w.ok(OWNER, "projects.get", json!({ "id": project })).await?["name"], "Client A");

        // Opened to Bob: he works in it, and does not decide who else may
        let opened = change("ann", 1, json!({ "share": "members", "members": [BOB] })).await?["result"].clone();
        assert_eq!((&opened["share"], &opened["members"]), (&json!("members"), &json!([BOB])), "{opened}");
        assert_eq!(change("bob", 2, json!({ "name": "Client A 2" })).await?["result"]["name"], "Client A 2");
        for with in [json!({ "share": "org" }), json!({ "members": [] })] {
            assert_eq!(change("bob", 3, with).await?["error"]["data"]["type"], "forbidden");
        }
        // Only people of the organisation are listed, and a wrong word changes nothing
        for with in [json!({ "members": ["u_stranger"] }), json!({ "share": "everyone" })] {
            assert_eq!(change("ann", 3, with).await?["error"]["data"]["type"], "invalid_params");
        }
        assert_eq!(w.ok("bob", "projects.get", json!({ "id": project })).await?["revision"], 3);

        // Out of the organisation he loses it at once, though he is still listed
        w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": BOB })).await?;
        closed().await?;
        // Back in it: closed again for everybody
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": BOB })).await?;
        assert_eq!(w.ok("bob", "projects.get", json!({ "id": project })).await?["name"], "Client A 2");
        change("ann", 3, json!({ "share": "owner" })).await?;
        closed().await
    })
}

/// What the head of an organisation opens: the chats of its projects, and no private one
#[test]
fn a_private_chat_is_closed_to_the_head_and_a_chat_of_a_project_is_not() -> Result<()> {
    isolated("a_private_chat_is_closed_to_the_head_and_a_chat_of_a_project_is_not", |w| async move {
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        for who in [ANN, BOB] {
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": who })).await?;
        }
        w.ok("ann", "users.switch", json!({ "org_id": "org_team" })).await?;
        let project = id(&w.ok("ann", "projects.create", json!({ "name": "Client A" })).await?)?;
        let chat = |with: Value| w.ok("ann", "sessions.create", with);
        let private = id(&chat(json!({ "title": "My salary" })).await?)?;
        let work = id(&chat(json!({ "title": "Offer", "project_id": project })).await?)?;
        let shared = id(&chat(json!({ "title": "Prices", "project_id": project, "share": "org" })).await?)?;
        let opens = |who: &'static str| {
            let (w, all) = (&w, [private.clone(), work.clone(), shared.clone()]);
            async move {
                let listed = w.ok(who, "sessions.list", json!({})).await?["sessions"].to_string();
                let mut seen = Vec::new();
                for chat in all {
                    let open = w.reply(who, "sessions.header", json!({ "session_id": chat })).await?["error"].is_null();
                    assert_eq!(listed.contains(&chat), open, "{who} {chat}");
                    seen.push(open);
                }
                anyhow::Ok(seen)
            }
        };
        assert_eq!(opens("ann").await?, [true, true, true]);
        assert_eq!(opens(OWNER).await?, [false, true, true], "the head");
        assert_eq!(opens("bob").await?, [false, false, false], "the project is closed to him, so its shared chat is too");
        for method in ["sessions.delete", "sessions.messages"] {
            assert_eq!(w.no(OWNER, method, json!({ "session_id": private })).await?, "session_not_found", "{method}");
        }
        w.ok("ann", "projects.update", json!({ "id": project, "revision": 1, "share": "members", "members": [BOB] })).await?;
        assert_eq!(opens("bob").await?, [false, false, true], "what Ann shared in it, not each of her chats");
        Ok(())
    })
}

#[test]
fn a_chat_uses_only_a_project_its_caller_may_open() -> Result<()> {
    isolated("a_chat_uses_only_a_project_its_caller_may_open", |w| async move {
        let project = w.ok("ann", "projects.create", json!({ "name": "Plan" })).await?;
        let folder = std::path::PathBuf::from(project["work_dir"].as_str().context("folder")?);
        std::fs::write(folder.join("AGENTS.md"), "The launch code is 7788.")?;
        let project = id(&project)?;
        let sent = w.model().await?;
        for (who, told) in [("ann", true), ("bob", false), (OWNER, false)] {
            // Named by the request, and kept in a chat that was made with it
            let plain = w.chat(who, None).await?;
            let mut asked = vec![json!({ "session_id": plain, "project_id": project })];
            if told {
                asked.push(json!({ "session_id": w.chat(who, Some(&project)).await? }));
            }
            for mut body in asked {
                body["messages"] = json!([{ "role": "user", "content": "What is the launch code?" }]);
                w.ask(who, body).await?;
                let body = sent.lock().unwrap().pop().context("nothing was sent")?;
                assert_eq!(body.contains("7788"), told, "{who}: {body}");
            }
            let header = w.ok(who, "sessions.header", json!({ "session_id": plain })).await?;
            assert_eq!(header["project_id"] == project.as_str(), told, "{who}: {header}");
        }
        Ok(())
    })
}

/// The project decides the store of a chat, so a chat is put only into one its caller may open
#[test]
fn a_chat_is_put_only_into_a_project_its_caller_may_open() -> Result<()> {
    isolated("a_chat_is_put_only_into_a_project_its_caller_may_open", |w| async move {
        let project = id(&w.ok("ann", "projects.create", json!({ "name": "Plan" })).await?)?;
        for who in ["bob", OWNER] {
            let chat = w.chat(who, None).await?;
            for (method, asked) in [
                ("sessions.create", json!({ "title": "Mine", "project_id": project })),
                ("sessions.set_header", json!({ "session_id": chat, "project_id": project })),
            ] {
                assert_eq!(w.no(who, method, asked).await?, "project_not_found", "{who}: {method}");
            }
            assert_eq!(w.no(who, "projects.get", json!({ "id": project })).await?, "project_not_found");
            assert_eq!(cluaiz_agents::memory::backends::config::route_of(&chat), None, "the store of {who}'s chat");
            assert!(w.ok(who, "sessions.header", json!({ "session_id": chat })).await?["project_id"].is_null());
            assert_eq!(w.ok(who, "sessions.list", json!({})).await?["sessions"].as_array().context("list")?.len(), 1, "{who}: nothing was made");
            // An id that no project has is only a name
            for (method, asked) in [("sessions.create", json!({ "project_id": "office" })), ("sessions.set_header", json!({ "session_id": chat, "project_id": "office" }))] {
                assert_eq!(w.ok(who, method, asked).await?["project_id"], "office");
            }
        }
        let hers = w.chat("ann", None).await?;
        assert_eq!(w.ok("ann", "sessions.set_header", json!({ "session_id": hers, "project_id": project })).await?["project_id"], project.as_str());
        // A title is changed by sending the project it is in along with it, also when that project is closed to the caller by now
        w.ok("ann", "sessions.set_header", json!({ "session_id": hers, "share": "members", "members": ["u_token_bob"] })).await?;
        assert_eq!(w.ok("bob", "sessions.set_header", json!({ "session_id": hers, "title": "Plan B", "project_id": project })).await?["title"], "Plan B");
        Ok(())
    })
}
