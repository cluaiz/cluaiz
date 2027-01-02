//! Teams of an organisation and what is shared with them, leaving, taking back a deletion, logo and banner.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use home::{isolated, World, OWNER};
use serde_json::{json, Value};

/// A whole WebP image of one pixel
const WEBP: &str = "data:image/webp;base64,UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA";

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

struct Person {
    id: String,
    key: String,
}

/// `org_acme` of the Engine's owner with Sita (admin), Ravi and John (members) and Vee (viewer); Out is outside
async fn acme(w: &World) -> Result<[Person; 5]> {
    w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 12 } })).await?;
    w.ok(OWNER, "orgs.create", json!({ "name": "Acme" })).await?;
    let mut people = Vec::new();
    for (name, role) in [("sita", "admin"), ("ravi", "member"), ("john", "member"), ("vee", "viewer"), ("out", "")] {
        let made = w.ok(OWNER, "tokens.create", json!({ "name": name })).await?;
        let person = Person { id: text(&made, "user"), key: text(&made, "token") };
        if !role.is_empty() {
            w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_acme", "user_id": person.id, "role": role })).await?;
        }
        people.push(person);
    }
    people.try_into().map_err(|_| anyhow::anyhow!("five people"))
}

async fn team(w: &World, who: &str, name: &str, members: &[&str]) -> Result<String> {
    let made = w.ok(who, "orgs.create_team", json!({ "org_id": "org_acme", "name": name, "members": members })).await?;
    Ok(text(&made, "team_id"))
}

async fn change(w: &World, who: &str, team: &str, what: Value) -> Result<Value> {
    let mut params = json!({ "org_id": "org_acme", "team_id": team });
    params.as_object_mut().context("params")?.extend(what.as_object().context("change")?.clone());
    w.ok(who, "orgs.update_team", params).await
}

async fn opens(w: &World, who: &str, chat: &str) -> bool {
    w.ok(who, "sessions.page", json!({ "session_id": chat })).await.is_ok()
}

async fn sees(w: &World, who: &str, project: &str) -> Result<bool> {
    let list = w.ok(who, "projects.list", json!({})).await?;
    Ok(list["projects"].as_array().context("projects")?.iter().any(|one| one["id"] == project))
}

#[test]
fn a_team_opens_what_is_shared_with_it_to_its_people_only() -> Result<()> {
    isolated("a_team_opens_what_is_shared_with_it_to_its_people_only", |w| async move {
        let [sita, ravi, john, vee, out] = acme(&w).await?;
        let design = team(&w, OWNER, "Design", &[&ravi.id, &vee.id]).await?;
        w.ok(&sita.key, "users.switch", json!({ "org_id": "org_acme" })).await?;
        let chat = w.chat(&sita.key, None).await?;
        let shared = json!({ "session_id": chat, "share": "members", "members": [design] });
        w.ok(&sita.key, "sessions.set_header", shared).await?;
        let project = w.ok(&sita.key, "projects.create", json!({ "name": "Site" })).await?;
        let (id, revision) = (text(&project, "id"), project["revision"].clone());
        w.ok(&sita.key, "projects.update", json!({ "id": id, "revision": revision, "share": "members", "members": [design] })).await?;
        assert!(opens(&w, &ravi.key, &chat).await && sees(&w, &ravi.key, &id).await?, "in the team");
        assert!(opens(&w, &vee.key, &chat).await && sees(&w, &vee.key, &id).await?, "a viewer in the team");
        assert_eq!(w.no(&vee.key, "sessions.set_header", json!({ "session_id": chat, "title": "Mine" })).await?, "forbidden", "and only reads");
        for who in [&john.key, &out.key] {
            assert!(!opens(&w, who, &chat).await && !sees(&w, who, &id).await?, "not in the team");
        }
        assert!(!opens(&w, OWNER, &chat).await, "a chat is not open to the head of the organisation by itself");

        // Who comes in or goes out gains or loses it at once
        change(&w, &sita.key, &design, json!({ "add": [john.id], "remove": [ravi.id] })).await?;
        assert!(opens(&w, &john.key, &chat).await && sees(&w, &john.key, &id).await?);
        assert!(!opens(&w, &ravi.key, &chat).await && !sees(&w, &ravi.key, &id).await?);
        // Out of the organisation is out of the team, and coming back does not bring it back
        w.ok(OWNER, "orgs.remove_member", json!({ "org_id": "org_acme", "user_id": john.id })).await?;
        assert!(!opens(&w, &john.key, &chat).await && !sees(&w, &john.key, &id).await?);
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_acme", "user_id": john.id })).await?;
        assert!(!opens(&w, &john.key, &chat).await && !sees(&w, &john.key, &id).await?);
        // The same after a new start of the Engine
        let again = World::started(&w.home);
        assert!(opens(&again, &vee.key, &chat).await && !opens(&again, &john.key, &chat).await);
        // A deleted team opens nothing, and a new one with its name neither
        let org = w.ok(OWNER, "orgs.delete_team", json!({ "org_id": "org_acme", "team_id": design })).await?;
        assert!(org.get("teams").is_none(), "{org}");
        team(&w, OWNER, "Design", &[&vee.id]).await?;
        assert!(!opens(&w, &vee.key, &chat).await && !sees(&w, &vee.key, &id).await?);
        Ok(())
    })
}

#[test]
fn a_team_of_another_organisation_opens_nothing() -> Result<()> {
    isolated("a_team_of_another_organisation_opens_nothing", |w| async move {
        let [sita, ravi, ..] = acme(&w).await?;
        w.ok(&ravi.key, "orgs.create", json!({ "name": "Other" })).await?;
        let other = text(&w.ok(&ravi.key, "orgs.create_team", json!({ "org_id": "org_other", "name": "Mine", "members": [ravi.id] })).await?, "team_id");
        w.ok(&sita.key, "users.switch", json!({ "org_id": "org_acme" })).await?;
        let chat = w.chat(&sita.key, None).await?;
        w.ok(&sita.key, "sessions.set_header", json!({ "session_id": chat, "share": "members", "members": [other] })).await?;
        assert!(!opens(&w, &ravi.key, &chat).await);
        let project = w.ok(&sita.key, "projects.create", json!({ "name": "Site" })).await?;
        let wrong = json!({ "id": project["id"], "revision": project["revision"], "share": "members", "members": [other] });
        assert!(w.ok(&sita.key, "projects.update", wrong).await.is_err(), "a project names its own organisation's teams");
        Ok(())
    })
}

#[test]
fn only_admins_change_teams_and_a_refused_change_saves_nothing() -> Result<()> {
    isolated("only_admins_change_teams_and_a_refused_change_saves_nothing", |w| async move {
        let [sita, ravi, _, vee, out] = acme(&w).await?;
        let design = team(&w, &sita.key, " Design ", &[&ravi.id, "u_owner", &ravi.id]).await?;
        let seen = |org: &Value| org["teams"][0].clone();
        let before = w.ok(&ravi.key, "orgs.get", json!({ "org_id": "org_acme" })).await?;
        assert_eq!((text(&seen(&before), "name"), seen(&before)["members"].clone()), ("Design".into(), json!([ravi.id, "u_owner"])), "a member sees the teams");
        for who in [&ravi.key, &vee.key] {
            assert_eq!(w.no(who, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales" })).await?, "forbidden");
            assert_eq!(w.no(who, "orgs.update_team", json!({ "org_id": "org_acme", "team_id": design, "add": [vee.id] })).await?, "forbidden");
            assert_eq!(w.no(who, "orgs.delete_team", json!({ "org_id": "org_acme", "team_id": design })).await?, "forbidden");
        }
        assert_eq!(w.no(&out.key, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales" })).await?, "org_not_found");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "DESIGN" })).await?, "team_exists");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "  " })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales", "members": [out.id] })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_u_owner", "name": "Sales" })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.update_team", json!({ "org_id": "org_acme", "team_id": design, "name": "New", "remove": [ravi.id], "add": [out.id] })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.update_team", json!({ "org_id": "org_acme", "team_id": "team_none", "name": "New" })).await?, "team_not_found");
        assert_eq!(w.no(OWNER, "orgs.add_member", json!({ "org_id": "org_acme", "user_id": design })).await?, "invalid_params", "a team is no person");
        assert_eq!(w.ok(OWNER, "orgs.get", json!({ "org_id": "org_acme" })).await?["teams"], before["teams"]);
        // Its own name in other letters is free for it
        assert_eq!(text(&seen(&change(&w, OWNER, &design, json!({ "name": "design" })).await?), "name"), "design");
        // Changes at the same time all stay
        let names: Vec<String> = (0..12).map(|n| format!("Team {n}")).collect();
        for made in futures::future::join_all(names.iter().map(|name| team(&w, OWNER, name, &[]))).await {
            made?;
        }
        assert_eq!(w.ok(OWNER, "orgs.get", json!({ "org_id": "org_acme" })).await?["teams"].as_array().context("teams")?.len(), 13);
        Ok(())
    })
}

#[test]
fn a_person_leaves_and_an_admin_takes_back_a_deletion() -> Result<()> {
    isolated("a_person_leaves_and_an_admin_takes_back_a_deletion", |w| async move {
        let [sita, ravi, _, vee, out] = acme(&w).await?;
        let design = team(&w, OWNER, "Design", &[&ravi.id]).await?;
        w.ok(&ravi.key, "users.switch", json!({ "org_id": "org_acme" })).await?;
        let own = w.chat(&ravi.key, None).await?;
        let personal = format!("org_{}", ravi.id);
        assert_eq!(w.ok(&ravi.key, "orgs.leave", json!({ "org_id": "org_acme" })).await?, json!({ "left": "org_acme", "working_org": personal }));
        assert!(opens(&w, &ravi.key, &own).await, "their own chat stays theirs");
        assert_eq!(w.no(&ravi.key, "orgs.get", json!({ "org_id": "org_acme" })).await?, "org_not_found");
        let org = w.ok(OWNER, "orgs.get", json!({ "org_id": "org_acme" })).await?;
        assert!(!org.to_string().contains(&ravi.id), "{org}");
        assert_eq!(org["teams"][0]["id"], json!(design), "the team stays");
        for who in [&ravi.key, &out.key] {
            assert_eq!(w.no(who, "orgs.leave", json!({ "org_id": "org_acme" })).await?, "org_not_found");
        }
        assert_eq!(w.no(OWNER, "orgs.leave", json!({ "org_id": "org_acme" })).await?, "org_owner");
        assert_eq!(w.no(OWNER, "orgs.leave", json!({ "org_id": "org_u_owner" })).await?, "org_owner");

        w.ok(&sita.key, "orgs.delete", json!({ "org_id": "org_acme" })).await?;
        assert_eq!(w.no(&vee.key, "orgs.restore", json!({ "org_id": "org_acme" })).await?, "forbidden");
        let back = w.ok(&sita.key, "orgs.restore", json!({ "org_id": "org_acme" })).await?;
        assert!(back.get("deleting_after").is_none(), "{back}");
        assert_eq!(w.ok(&sita.key, "users.switch", json!({ "org_id": "org_acme" })).await?["working_org"], "org_acme");
        Ok(())
    })
}

#[test]
fn an_organisation_shows_its_people_one_logo_banner_and_text() -> Result<()> {
    isolated("an_organisation_shows_its_people_one_logo_banner_and_text", |w| async move {
        let [sita, ravi, _, _, out] = acme(&w).await?;
        let set = json!({ "org_id": "org_acme", "about": " We build sites. ", "logo": WEBP, "banner": WEBP, "banner_pattern": "pattern-3-x" });
        assert_eq!(w.no(&ravi.key, "orgs.update", set.clone()).await?, "forbidden");
        let org = w.ok(&sita.key, "orgs.update", set).await?;
        let version = text(&org, "logo");
        assert_eq!((text(&org, "about"), version.len(), text(&org, "banner_pattern")), ("We build sites.".into(), 16, "pattern-3-x".into()));
        let again = World::started(&w.home);
        for which in ["logo", "banner"] {
            let read = again.ok(&ravi.key, "orgs.picture", json!({ "org_id": "org_acme", "which": which })).await?;
            assert_eq!(read, json!({ "org_id": "org_acme", "which": which, "version": version, "picture": WEBP }));
            assert_eq!(w.no(&out.key, "orgs.picture", json!({ "org_id": "org_acme", "which": which })).await?, "org_not_found");
        }
        // One wrong part refuses all of it
        for wrong in [json!({ "banner": "data:image/svg+xml;base64,PHN2Zz4=" }), json!({ "about": "x".repeat(2001) }), json!({ "settings": { "default_share": "all" } })] {
            let mut params = json!({ "org_id": "org_acme", "name": "Changed", "logo": null });
            params.as_object_mut().context("params")?.extend(wrong.as_object().context("wrong")?.clone());
            assert_eq!(w.no(OWNER, "orgs.update", params).await?, "invalid_params");
        }
        let kept = w.ok(OWNER, "orgs.get", json!({ "org_id": "org_acme" })).await?;
        assert_eq!((text(&kept, "name"), text(&kept, "logo")), ("Acme".into(), version));
        // null takes the logo away, and what was not sent stays
        let less = w.ok(OWNER, "orgs.update", json!({ "org_id": "org_acme", "logo": null, "about": "" })).await?;
        assert!(less.get("logo").is_none() && less.get("about").is_none() && less.get("banner").is_some(), "{less}");
        assert_eq!(w.ok(&ravi.key, "orgs.picture", json!({ "org_id": "org_acme", "which": "logo" })).await?["picture"], Value::Null);
        Ok(())
    })
}
