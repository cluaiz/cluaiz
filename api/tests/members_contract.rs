//! What the people of an organisation see of each other, and how a person's access ends.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use axum::{body::Body, http::Request};
use cluaiz_agents::memory::directory::{self, Member};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use tower::ServiceExt;

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

/// A person with a key of their own
struct Person {
    id: String,
    key: String,
}

async fn person(w: &World, name: &str) -> Result<Person> {
    let made = w.ok(OWNER, "tokens.create", json!({ "name": name })).await?;
    Ok(Person { id: text(&made, "user"), key: text(&made, "token") })
}

/// `org_team` of the Engine's owner with a head, a member and a viewer, and two people outside
async fn team(w: &World) -> Result<[Person; 5]> {
    w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 12 } })).await?;
    w.ok(OWNER, "orgs.create", json!({ "name": "Team" })).await?;
    let people = [person(w, "sita").await?, person(w, "ravi").await?, person(w, "meera").await?, person(w, "ann").await?, person(w, "bob").await?];
    for (one, role) in people.iter().zip(["admin", "member", "viewer"]) {
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": one.id, "role": role })).await?;
    }
    Ok(people)
}

/// Id, role and name of each member
fn people(org: &Value) -> Vec<(String, String, Value)> {
    org["members"].as_array().into_iter().flatten().map(|one| (text(one, "user"), text(one, "role"), one["name"].clone())).collect()
}

/// The HTTP status of a call without any key, while the Engine asks for one
async fn without_key(w: &World, method: &str, params: Value) -> Result<u16> {
    w.ok(OWNER, "config.set", json!({ "section": "engine", "patch": { "api_auth": { "required": true } } })).await?;
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json").body(Body::from(body))?;
    Ok(w.router.clone().oneshot(request).await?.status().as_u16())
}

#[test]
fn people_inside_an_organisation_see_names_and_nobody_else_does() -> Result<()> {
    isolated("people_inside_an_organisation_see_names_and_nobody_else_does", |w| async move {
        let [head, member, viewer, ann, bob] = team(&w).await?;
        let all = [(&head, "admin", "sita"), (&member, "member", "ravi"), (&viewer, "viewer", "meera")].map(|(one, role, name)| (one.id.clone(), role.to_string(), json!(name)));
        for who in [OWNER, &head.key, &member.key, &viewer.key] {
            let org = w.ok(who, "orgs.get", json!({ "org_id": "org_team" })).await?;
            assert_eq!((people(&org), text(&org, "owner"), text(&org, "owner_name")), (all.to_vec(), "u_owner".into(), "Owner".into()));
            let listed = w.ok(who, "orgs.list", json!({})).await?;
            let team = listed["orgs"].as_array().context("orgs")?.iter().find(|org| org["id"] == "org_team").context("team")?;
            assert_eq!(people(team), all);
        }
        for outsider in [&ann.key, &bob.key] {
            assert_eq!(w.no(outsider, "orgs.get", json!({ "org_id": "org_team" })).await?, "org_not_found");
            let listed = w.ok(outsider, "orgs.list", json!({})).await?.to_string();
            assert!(!listed.contains("sita") && !listed.contains(&head.id), "{listed}");
        }
        // The head, who is not the Engine's owner, still gets no list of everybody
        assert_eq!(w.no(&head.key, "users.list", json!({})).await?, "forbidden");

        // Names are read from the users and not kept in the organisation
        let mut org = directory::org("org_team")?.context("team")?;
        assert!(!serde_json::to_string(&org)?.contains("\"sita\""));
        // A member whose record is gone, or cannot be read, keeps nobody from the list
        org.members.push(Member::new("u_gone", "member"));
        directory::save_org(&org)?;
        std::fs::write(directory::user_dir(&member.id).join("user.json"), "broken")?;
        let seen = w.ok(&head.key, "orgs.get", json!({ "org_id": "org_team" })).await?;
        assert_eq!(people(&seen)[1], (member.id, "member".into(), Value::Null));
        assert_eq!(people(&seen)[3], ("u_gone".into(), "member".into(), Value::Null));
        assert_eq!(without_key(&w, "orgs.get", json!({ "org_id": "org_team" })).await?, 401);
        Ok(())
    })
}

#[test]
fn a_person_taken_out_sees_no_names_any_more() -> Result<()> {
    isolated("a_person_taken_out_sees_no_names_any_more", |w| async move {
        let [head, member, ..] = team(&w).await?;
        let left = w.ok(&head.key, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": member.id })).await?;
        assert_eq!(left["members"].as_array().map(Vec::len), Some(2));
        assert_eq!(w.no(&member.key, "orgs.get", json!({ "org_id": "org_team" })).await?, "org_not_found");
        Ok(())
    })
}
