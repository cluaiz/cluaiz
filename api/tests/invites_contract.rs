//! How a person comes into an organisation with an invitation, and what its code does not open.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use axum::{body::Body, http::Request};
use cluaiz_agents::memory::directory;
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use tower::ServiceExt;

const ANN: &str = "u_token_ann";
const BOB: &str = "u_token_bob";

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

async fn team(w: &World) -> Result<()> {
    w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await.map(drop)
}

/// The code of a new invitation of `who` to the team
async fn code(w: &World, who: &str, more: Value) -> Result<String> {
    let mut params = json!({ "org_id": "org_team" });
    params.as_object_mut().context("object")?.extend(more.as_object().cloned().unwrap_or_default());
    Ok(text(&w.ok(who, "invites.create", params).await?, "code"))
}

/// The status of a request with this Bearer token
async fn status(w: &World, bearer: &str, method: &str, path: &str) -> Result<u16> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "users.me", "params": {}, "model": "mock/writer", "messages": [{ "role": "user", "content": "Hi" }] });
    let request = Request::builder().method(method).uri(path).header("content-type", "application/json").header("authorization", format!("Bearer {bearer}"));
    Ok(w.router.clone().oneshot(request.body(Body::from(body.to_string()))?).await?.status().as_u16())
}

fn role(user: &str) -> Result<Option<String>> {
    Ok(directory::org("org_team")?.context("team")?.role_of(user).map(str::to_string))
}

fn file() -> std::path::PathBuf {
    cluaiz_core::EnvironmentManager::current().config_dir().join("permission.json")
}

#[test]
fn a_new_person_gets_a_user_and_a_key_once() -> Result<()> {
    isolated("a_new_person_gets_a_user_and_a_key_once", |w| async move {
        team(&w).await?;
        let made = w.ok(OWNER, "invites.create", json!({ "org_id": "org_team", "role": "viewer", "name": "Sita Devi" })).await?;
        let code = text(&made, "code");
        assert_eq!((made["new_user"].as_bool(), made["keys_left"].as_u64()), (Some(true), Some(3)));
        assert!(!std::fs::read_to_string(file())?.contains(&code), "the file holds a hash only");
        let listed = w.ok(OWNER, "invites.list", json!({ "org_id": "org_team" })).await?;
        assert!(listed["invites"][0]["id"] == made["id"] && !listed.to_string().contains(&code));
        assert!(w.ok(OWNER, "config.get", json!({})).await?.to_string().find("inv-cluaiz-").is_none());

        let shown = w.ok(&code, "invites.show", json!({})).await?;
        assert_eq!((text(&shown, "org_name"), text(&shown, "role"), text(&shown, "name")), ("Team".into(), "viewer".into(), "Sita Devi".into()));

        let joined = w.ok(&code, "invites.accept", json!({})).await?;
        let (key, user) = (text(&joined, "token"), text(&joined, "user"));
        assert_eq!((text(&joined, "key_name"), role(&user)?), ("sita-devi".into(), Some("viewer".into())));
        let me = w.ok(&key, "users.me", json!({})).await?;
        assert_eq!((text(&me["user"], "id"), text(&me["user"], "name")), (user.clone(), "Sita Devi".into()));
        assert!(me["orgs"].to_string().contains("org_team"));
        // A person like any other key: not the owner
        assert_eq!(w.no(&key, "tokens.list", json!({})).await?, "forbidden");
        assert_eq!(w.no(&key, "invites.list", json!({ "org_id": "org_team" })).await?, "forbidden");

        // The code is a wrong key from now on, and no other caller can use it
        assert_eq!(status(&w, &code, "POST", "/v1/cep").await?, 401);
        assert_eq!(w.no("ann", "invites.accept", json!({ "code": code })).await?, "invite_not_found");
        assert_eq!(w.ok(OWNER, "invites.list", json!({ "org_id": "org_team" })).await?["invites"], json!([]));
        // The key is saved: the Engine started again knows it
        assert_eq!(text(&World::started(&w.home).ok(&key, "users.me", json!({})).await?["user"], "id"), user);
        Ok(())
    })
}

#[test]
fn a_code_opens_nothing_but_its_invitation() -> Result<()> {
    isolated("a_code_opens_nothing_but_its_invitation", |w| async move {
        team(&w).await?;
        let code = code(&w, OWNER, json!({ "name": "Sita" })).await?;
        for (method, path) in [("POST", "/v1/chat/completions"), ("GET", "/v1/models"), ("POST", "/v1/embeddings"), ("POST", "/api/chat"), ("GET", "/api/tags"), ("POST", "/mcp")] {
            assert_eq!(status(&w, &code, method, path).await?, 403, "{path}");
        }
        for method in ["users.me", "orgs.list", "sessions.list", "models.list", "config.get", "tokens.list", "users.list"] {
            assert_eq!(w.no(&code, method, json!({})).await?, "forbidden", "{method}");
        }
        // Inside the group too: it is no member
        assert_eq!(w.no(&code, "invites.list", json!({ "org_id": "org_team" })).await?, "org_not_found");
        assert_eq!(w.no(&code, "invites.create", json!({ "org_id": "org_team" })).await?, "org_not_found");
        assert_eq!(w.no(&code, "invites.cancel", json!({ "org_id": "org_team", "invite_id": "x" })).await?, "org_not_found");
        // A second code in the parameters does not change which invitation the caller holds
        let other = self::code(&w, OWNER, json!({ "name": "Ravi", "role": "admin" })).await?;
        assert_eq!(text(&w.ok(&code, "invites.accept", json!({ "code": other })).await?, "role"), "member");
        assert_eq!(status(&w, &other, "POST", "/v1/cep").await?, 200);
        Ok(())
    })
}

#[test]
fn who_signs_in_already_joins_as_themselves() -> Result<()> {
    isolated("who_signs_in_already_joins_as_themselves", |w| async move {
        team(&w).await?;
        let first = code(&w, OWNER, json!({ "role": "admin" })).await?;
        assert_eq!(w.no(OWNER, "invites.accept", json!({ "code": first })).await?, "already_member");
        assert_eq!(w.no("ann", "invites.accept", json!({})).await?, "invalid_params");
        let joined = w.ok("ann", "invites.accept", json!({ "code": first })).await?;
        assert_eq!((text(&joined, "user").as_str(), joined.get("token"), role(ANN)?.as_deref()), (ANN, None, Some("admin")));
        assert_eq!(w.ok(OWNER, "tokens.list", json!({})).await?["tokens"].as_array().map(Vec::len), Some(2), "no new key");

        // An admin who is not the owner invites those who sign in already, and cannot make keys
        let second = code(&w, "ann", json!({ "name": "More" })).await?;
        assert_eq!(w.no(&second, "invites.accept", json!({})).await?, "sign_in_first");
        // A member who tries it again keeps their role, and the invitation stays
        assert_eq!(w.no("ann", "invites.accept", json!({ "code": second })).await?, "already_member");
        assert_eq!(text(&w.ok("bob", "invites.accept", json!({ "code": second })).await?, "user"), BOB);
        assert_eq!(role(BOB)?.as_deref(), Some("member"));
        for params in [json!({ "org_id": "org_team" }), json!({ "org_id": "org_team", "role": "admin" })] {
            assert_eq!(w.no("bob", "invites.create", params).await?, "forbidden");
        }
        Ok(())
    })
}

#[test]
fn an_invitation_ends() -> Result<()> {
    isolated("an_invitation_ends", |w| async move {
        team(&w).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN, "role": "admin" })).await?;
        // Cancelled, and only by its own organisation
        w.ok("bob", "orgs.create", json!({ "name": "Other", "org_id": "org_other" })).await?;
        let made = w.ok(OWNER, "invites.create", json!({ "org_id": "org_team", "name": "Sita" })).await?;
        assert_eq!(w.no("bob", "invites.cancel", json!({ "org_id": "org_other", "invite_id": made["id"] })).await?, "invite_not_found");
        assert_eq!(w.no("bob", "invites.cancel", json!({ "org_id": "org_team", "invite_id": made["id"] })).await?, "org_not_found");
        w.ok("ann", "invites.cancel", json!({ "org_id": "org_team", "invite_id": made["id"] })).await?;
        assert_eq!(status(&w, &text(&made, "code"), "POST", "/v1/cep").await?, 401);

        // The one who made it is no admin any more
        let by_ann = code(&w, "ann", json!({})).await?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": ANN, "role": "member" })).await?;
        assert_eq!(w.no("bob", "invites.accept", json!({ "code": by_ann })).await?, "invite_not_found");

        // The organisation is marked for deletion
        let last = code(&w, OWNER, json!({ "name": "Ravi" })).await?;
        w.ok(OWNER, "orgs.delete", json!({ "org_id": "org_team" })).await?;
        assert_eq!(status(&w, &last, "POST", "/v1/cep").await?, 401);
        assert_eq!(w.no("bob", "invites.accept", json!({ "code": by_ann })).await?, "invite_not_found");
        assert_eq!(w.no(OWNER, "invites.create", json!({ "org_id": "org_team" })).await?, "org_deleting");

        // Its time is over
        w.ok(OWNER, "orgs.create", json!({ "name": "Late", "org_id": "org_late" })).await?;
        let late = w.ok(OWNER, "invites.create", json!({ "org_id": "org_late", "name": "Zed" })).await?;
        let path = file();
        let saved = std::fs::read_to_string(&path)?;
        assert!(saved.contains(&text(&late, "expires_at")));
        std::fs::write(&path, saved.replace(&text(&late, "expires_at"), "2026-01-01T00:00:00+00:00"))?;
        let later = World::started(&w.home);
        assert_eq!(status(&later, &text(&late, "code"), "POST", "/v1/cep").await?, 401);
        assert_eq!(later.ok(OWNER, "invites.list", json!({ "org_id": "org_late" })).await?["invites"], json!([]));
        Ok(())
    })
}

#[test]
fn a_refused_invitation_stays_open() -> Result<()> {
    isolated("a_refused_invitation_stays_open", |w| async move {
        team(&w).await?;
        for wrong in [json!({ "role": "owner" }), json!({ "expires_in_days": 0 }), json!({ "expires_in_days": 366 }), json!({ "name": "a\nb" }), json!({ "name": "a".repeat(101) })] {
            let mut params = json!({ "org_id": "org_team" });
            params.as_object_mut().context("object")?.extend(wrong.as_object().cloned().unwrap_or_default());
            assert_eq!(w.no(OWNER, "invites.create", params).await?, "invalid_params", "{wrong}");
        }
        assert_eq!(w.no(OWNER, "invites.create", json!({ "org_id": "org_u_owner" })).await?, "invalid_params");

        let code = code(&w, OWNER, json!({})).await?;
        assert_eq!(w.no(&code, "invites.accept", json!({})).await?, "invalid_params", "a name is needed");
        w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 2 } })).await?;
        assert_eq!(w.no(&code, "invites.accept", json!({ "name": "सीता" })).await?, "token_limit");
        assert_eq!(directory::org("org_team")?.context("team")?.members.len(), 0);
        w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 5 } })).await?;
        let joined = w.ok(&code, "invites.accept", json!({ "name": "सीता" })).await?;
        assert_eq!(text(&joined, "key_name"), "key1");
        Ok(())
    })
}

#[test]
fn one_code_sent_many_times_at_once_lets_in_one() -> Result<()> {
    isolated("one_code_sent_many_times_at_once_lets_in_one", |w| async move {
        team(&w).await?;
        let code = code(&w, OWNER, json!({ "name": "Sita" })).await?;
        let calls = (0..8).map(|_| w.reply(&code, "invites.accept", json!({})));
        let others = (0..2).map(|n| w.reply(OWNER, "tokens.create", json!({ "name": format!("side{n}") })));
        let (replies, sides) = tokio::join!(futures::future::join_all(calls), futures::future::join_all(others));
        let joined = replies.iter().filter(|reply| reply.as_ref().is_ok_and(|reply| reply["result"]["token"].is_string())).count();
        assert_eq!((joined, directory::org("org_team")?.context("team")?.members.len()), (1, 1));
        // Keys made at the same moment are all kept
        assert!(sides.iter().all(|reply| reply.as_ref().is_ok_and(|reply| reply.get("result").is_some())), "{sides:?}");
        let names = w.ok(OWNER, "tokens.list", json!({})).await?["tokens"].to_string();
        assert!(["sita", "side0", "side1"].iter().all(|name| names.contains(&format!("\"{name}\""))), "{names}");
        Ok(())
    })
}
