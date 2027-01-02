//! A person a chat is opened to by name: in an organisation that counts while they are in it.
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

/// What Bob may do with the chat: whether it is in his list, then each call that succeeds
async fn bob_can(w: &World, chat: &str) -> Result<Vec<&'static str>> {
    let mut can = Vec::new();
    if w.ok("bob", "sessions.list", json!({})).await?["sessions"].to_string().contains(chat) {
        can.push("list");
    }
    let calls = [
        ("open", "sessions.page", json!({ "session_id": chat })),
        ("header", "sessions.header", json!({ "session_id": chat })),
        ("search", "sessions.search", json!({ "session_id": chat, "query": "heron" })),
        ("export", "sessions.export", json!({ "session_id": chat })),
        ("change", "sessions.set_header", json!({ "session_id": chat, "title": "By Bob" })),
    ];
    for (name, method, params) in calls {
        if w.reply("bob", method, params).await?["error"].is_null() {
            can.push(name);
        }
    }
    let other = w.chat("bob", None).await?;
    if w.ok("bob", "sessions.search", json!({ "session_id": other, "query": "heron", "scope": "all" })).await?.to_string().contains("blue heron") {
        can.push("search all");
    }
    Ok(can)
}

#[test]
fn a_listed_person_opens_a_chat_of_an_organisation_only_while_in_it() -> Result<()> {
    isolated("a_listed_person_opens_a_chat_of_an_organisation_only_while_in_it", |w| async move {
        w.model().await?;
        w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
        let join = |role: &'static str| w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": BOB, "role": role }));
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN })).await?;
        w.ok("ann", "users.switch", json!({ "org_id": "org_team" })).await?;
        let project = id(&w.ok("ann", "projects.create", json!({ "name": "Birds" })).await?)?;
        // A project is opened only to people of its organisation
        join("member").await?;
        w.ok("ann", "projects.update", json!({ "id": project, "revision": 1, "share": "members", "members": [BOB] })).await?;
        for project in [None, Some(project.as_str())] {
            join("member").await?;
            let chat = w.chat("ann", project).await?;
            w.ask("ann", json!({ "session_id": chat, "messages": [{ "role": "user", "content": "The blue heron stands in the river" }] })).await?;
            w.ok("ann", "sessions.set_header", json!({ "session_id": chat, "share": "members", "members": [BOB] })).await?;
            let all = ["list", "open", "header", "search", "export", "change", "search all"];
            assert_eq!(bob_can(&w, &chat).await?, all, "{project:?}");

            w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": BOB })).await?;
            assert_eq!(bob_can(&w, &chat).await?, Vec::<&str>::new(), "{project:?}");
            assert!(w.reply("bob", "projects.get", json!({ "id": self::project(project) })).await?.get("error").is_some());

            // In it again with another role: that role counts, not the one before
            join("viewer").await?;
            assert_eq!(bob_can(&w, &chat).await?, all.into_iter().filter(|what| *what != "change").collect::<Vec<_>>(), "{project:?}");
            w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": BOB })).await?;
        }
        Ok(())
    })
}

/// A project to ask for when the chat has none: one that nobody has
fn project(of: Option<&str>) -> &str {
    of.unwrap_or("no-such-project")
}

#[test]
fn a_chat_of_a_personal_organisation_is_open_to_those_it_lists() -> Result<()> {
    isolated("a_chat_of_a_personal_organisation_is_open_to_those_it_lists", |w| async move {
        let chat = w.chat("ann", None).await?;
        w.ok("ann", "sessions.set_header", json!({ "session_id": chat, "share": "members", "members": [BOB] })).await?;
        w.ok("bob", "sessions.page", json!({ "session_id": chat })).await?;
        w.ok("bob", "sessions.set_header", json!({ "session_id": chat, "title": "By Bob" })).await?;
        w.ok("ann", "sessions.set_header", json!({ "session_id": chat, "members": [] })).await?;
        assert_eq!(w.no("bob", "sessions.page", json!({ "session_id": chat })).await?, "session_not_found");
        Ok(())
    })
}
