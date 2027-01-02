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
    w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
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

/// The HTTP status a Bearer token gets
async fn status(w: &World, bearer: &str) -> Result<u16> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "users.me", "params": {} }).to_string();
    let request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json").header("authorization", format!("Bearer {bearer}"));
    Ok(w.router.clone().oneshot(request.body(Body::from(body))?).await?.status().as_u16())
}

fn is_member(org: &str, user: &str) -> Result<bool> {
    Ok(directory::org(org)?.context("organisation")?.members.iter().any(|member| member.user == user))
}

#[test]
fn the_owner_takes_a_person_out_and_ends_their_keys_everywhere() -> Result<()> {
    isolated("the_owner_takes_a_person_out_and_ends_their_keys_everywhere", |w| async move {
        let [head, member, viewer, ann, _] = team(&w).await?;
        let second = text(&w.ok(OWNER, "tokens.create", json!({ "name": "ravi-phone", "user": member.id })).await?, "token");
        w.ok(&ann.key, "orgs.create", json!({ "name": "Other", "org_id": "org_other" })).await?;
        w.ok(&ann.key, "orgs.add_member", json!({ "org_id": "org_other", "user_id": member.id })).await?;

        // Left out, or false: the keys stay, and the answer says nothing of keys
        for more in [json!({}), json!({ "end_keys": false }), json!({ "role": "member" })] {
            let mut params = json!({ "org_id": "org_team", "user_id": member.id });
            params.as_object_mut().context("object")?.extend(more.as_object().cloned().unwrap_or_default());
            let left = w.ok(OWNER, "orgs.remove_member", params).await?;
            assert!(left.get("ended_keys").is_none() && !is_member("org_team", &member.id)?, "{left}");
            assert_eq!((status(&w, &member.key).await?, status(&w, &second).await?), (200, 200));
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": member.id })).await?;
        }

        // A key that is made at the same moment is kept
        let (left, made) = tokio::join!(
            w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": member.id, "end_keys": true })),
            w.ok(OWNER, "tokens.create", json!({ "name": "side" }))
        );
        let (left, side) = (left?, text(&made?, "token"));
        assert_eq!((&left["ended_keys"]["names"], &left["ended_keys"]["everywhere"]), (&json!(["ravi", "ravi-phone"]), &json!(true)));
        assert!(text(&left["ended_keys"], "note").contains("other organisations"), "{left}");
        assert!(!is_member("org_team", &member.id)? && is_member("org_other", &member.id)?);
        let again = World::started(&w.home);
        for world in [&w, &again] {
            assert_eq!((status(world, &member.key).await?, status(world, &second).await?), (401, 401));
            for key in [&head.key, &viewer.key, &side, OWNER] {
                assert_eq!(status(world, key).await?, 200);
            }
        }
        // A person who has no key is taken out all the same
        directory::ensure_user("u_keyless")?;
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": "u_keyless" })).await?;
        let left = w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": "u_keyless", "end_keys": true })).await?;
        assert_eq!((&left["ended_keys"]["names"], is_member("org_team", "u_keyless")?), (&json!([]), false));
        Ok(())
    })
}

#[test]
fn nobody_else_ends_keys_and_a_refused_call_changes_nothing() -> Result<()> {
    isolated("nobody_else_ends_keys_and_a_refused_call_changes_nothing", |w| async move {
        let [head, member, viewer, ann, bob] = team(&w).await?;
        let end = |org: &str, user: &str| json!({ "org_id": org, "user_id": user, "end_keys": true });
        for who in [&head.key, &member.key, &viewer.key, &bob.key] {
            assert_eq!(w.no(who, "orgs.remove_member", end("org_team", &member.id)).await?, "forbidden");
        }
        let said = w.reply(&head.key, "orgs.remove_member", end("org_team", &member.id)).await?["error"]["message"].to_string();
        assert!(said.contains("Only the Engine's owner ends API keys: nothing was changed"), "{said}");
        // Without the choice the rules are as before
        for who in [&member.key, &viewer.key] {
            assert_eq!(w.no(who, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": head.id })).await?, "forbidden");
        }
        assert_eq!(w.no(&bob.key, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": head.id })).await?, "org_not_found");

        // An organisation of somebody else, where the Engine's owner is an admin
        w.ok(&ann.key, "orgs.create", json!({ "name": "Other", "org_id": "org_other" })).await?;
        assert_eq!(w.no(OWNER, "orgs.remove_member", end("org_other", &ann.id)).await?, "org_not_found");
        w.ok(&ann.key, "orgs.add_member", json!({ "org_id": "org_other", "user_id": "u_owner", "role": "admin" })).await?;
        assert_eq!(w.no(&ann.key, "orgs.remove_member", end("org_other", "u_owner")).await?, "forbidden");
        assert_eq!(w.no(OWNER, "orgs.remove_member", end("org_other", "u_owner")).await?, "invalid_params", "the owner's own access");
        assert_eq!(w.no(OWNER, "orgs.remove_member", end("org_other", &ann.id)).await?, "member_not_found", "it is hers");
        assert_eq!(w.no(OWNER, "orgs.remove_member", end("org_team", &bob.id)).await?, "member_not_found");
        assert_eq!(w.no(OWNER, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": member.id, "end_keys": "yes" })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.add_member", end("org_team", &member.id)).await?, "invalid_params");

        assert!(is_member("org_other", "u_owner")?);
        for one in [&head, &member, &viewer] {
            assert!(is_member("org_team", &one.id)? && status(&w, &one.key).await? == 200);
        }
        assert_eq!((status(&w, &ann.key).await?, status(&w, &bob.key).await?, status(&w, OWNER).await?), (200, 200, 200));
        assert_eq!(without_key(&w, "orgs.remove_member", end("org_team", &member.id)).await?, 401);
        assert!(is_member("org_team", &member.id)?);
        Ok(())
    })
}

#[test]
fn a_save_that_fails_leaves_the_member_and_the_key() -> Result<()> {
    isolated("a_save_that_fails_leaves_the_member_and_the_key", |w| async move {
        let [_, member, ..] = team(&w).await?;
        let params = json!({ "org_id": "org_team", "user_id": member.id, "end_keys": true });
        // A folder where the new file is written first: once for the keys, once for the organisation
        let keys = cluaiz_core::EnvironmentManager::current().config_dir().join("permission.json.tmp");
        let org = directory::org_dir("org_team").join(format!("org.json.{}.part", std::process::id()));
        for (blocked, error) in [(keys, "settings_not_saved"), (org, "")] {
            std::fs::create_dir(&blocked)?;
            assert_eq!(w.no(OWNER, "orgs.remove_member", params.clone()).await?, error);
            std::fs::remove_dir(&blocked)?;
            assert!(is_member("org_team", &member.id)?);
            for world in [&w, &World::started(&w.home)] {
                assert_eq!(status(world, &member.key).await?, 200, "{error}");
            }
        }
        w.ok(OWNER, "orgs.remove_member", params).await?;
        assert_eq!((status(&w, &member.key).await?, is_member("org_team", &member.id)?), (401, false));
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
