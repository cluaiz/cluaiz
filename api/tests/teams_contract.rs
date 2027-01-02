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
    w.ok(OWNER, "orgs.create", json!({ "name": "Acme", "org_id": "org_acme" })).await?;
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
    let made = w.ok(who, "orgs.create_team", json!({ "org_id": "org_acme", "name": name, "users": members })).await?;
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
        let id = text(&project, "id");
        assert!(!sees(&w, &ravi.key, &id).await?);
        change(&w, &sita.key, &design, json!({ "add_projects": [id] })).await?;
        assert_eq!(w.ok(&ravi.key, "projects.get", json!({ "id": id })).await?["teams"], json!([design]), "the project says its teams");
        assert!(opens(&w, &ravi.key, &chat).await && sees(&w, &ravi.key, &id).await?, "in the team");
        assert!(opens(&w, &vee.key, &chat).await && sees(&w, &vee.key, &id).await?, "a viewer in the team");
        assert_eq!(w.no(&vee.key, "sessions.set_header", json!({ "session_id": chat, "title": "Mine" })).await?, "forbidden", "and only reads");
        for who in [&john.key, &out.key] {
            assert!(!opens(&w, who, &chat).await && !sees(&w, who, &id).await?, "not in the team");
        }
        assert!(opens(&w, OWNER, &chat).await, "a shared chat is one of the organisation, which its head opens");
        let private = w.chat(&sita.key, None).await?;
        assert!(!opens(&w, OWNER, &private).await, "a private one is not");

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
        let (home, note) = (w.home.join("organisations/org_acme"), |text: &str| format!("---\nname: colours\ndescription: {text}\nstatus: confirmed\nsource: by hand\n---\n{text}\n"));
        std::fs::write(home.join("teams").join(&design).join(".agents/memory/colours.md"), note("Only black and white"))?;
        std::fs::write(home.join(".agents/memory/colours.md"), note("Green"))?;
        let org = w.ok(OWNER, "orgs.delete_team", json!({ "org_id": "org_acme", "team_id": design, "notes": "organisation" })).await?;
        assert!(!home.join("teams").join(&design).exists());
        let kept = |name: &str| std::fs::read_to_string(home.join(".agents/memory").join(name));
        assert!(kept("colours.md")?.contains("Green"), "a note of the organisation stays as it was");
        assert!(kept("colours-2.md")?.contains("Only black and white") && kept("colours-2.md")?.contains("source: by hand"));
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
        w.ok(&ravi.key, "orgs.create", json!({ "name": "Other", "org_id": "org_other" })).await?;
        let other = text(&w.ok(&ravi.key, "orgs.create_team", json!({ "org_id": "org_other", "name": "Mine", "users": [ravi.id] })).await?, "team_id");
        w.ok(&sita.key, "users.switch", json!({ "org_id": "org_acme" })).await?;
        let chat = w.chat(&sita.key, None).await?;
        w.ok(&sita.key, "sessions.set_header", json!({ "session_id": chat, "share": "members", "members": [other] })).await?;
        assert!(!opens(&w, &ravi.key, &chat).await);
        let project = w.ok(&sita.key, "projects.create", json!({ "name": "Site" })).await?;
        let wrong = json!({ "id": project["id"], "revision": project["revision"], "share": "members", "members": [other] });
        assert!(w.ok(&sita.key, "projects.update", wrong).await.is_err(), "a team is not listed in a project");
        let foreign = json!({ "org_id": "org_other", "team_id": other, "add_projects": [project["id"]] });
        assert_eq!(w.no(&ravi.key, "orgs.update_team", foreign).await?, "invalid_params", "a team gets projects of its own organisation only");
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
        assert_eq!((text(&seen(&before), "name"), seen(&before)["users"].clone()), ("Design".into(), json!([ravi.id, "u_owner"])), "a member sees the teams");
        for who in [&ravi.key, &vee.key] {
            assert_eq!(w.no(who, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales" })).await?, "forbidden");
            assert_eq!(w.no(who, "orgs.update_team", json!({ "org_id": "org_acme", "team_id": design, "add": [vee.id] })).await?, "forbidden");
            assert_eq!(w.no(who, "orgs.delete_team", json!({ "org_id": "org_acme", "team_id": design })).await?, "forbidden");
        }
        assert_eq!(w.no(&out.key, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales" })).await?, "org_not_found");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "DESIGN" })).await?, "team_exists");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "  " })).await?, "invalid_params");
        assert_eq!(w.no(OWNER, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Sales", "users": [out.id] })).await?, "invalid_params");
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

/// What a team does, who leads it, and a project that its owner, no admin, gives to it
#[test]
fn a_team_has_a_task_a_lead_and_projects() -> Result<()> {
    isolated("a_team_has_a_task_a_lead_and_projects", |w| async move {
        let [sita, ravi, john, vee, _] = acme(&w).await?;
        let made = w.ok(&sita.key, "orgs.create_team", json!({ "org_id": "org_acme", "name": "Website", "task": " The shop ", "lead": ravi.id, "users": [vee.id] })).await?;
        let (id, team) = (text(&made, "team_id"), made["teams"][0].clone());
        assert_eq!((text(&team, "task"), text(&team, "lead"), team["users"].clone(), team["projects"].clone()), ("The shop".into(), ravi.id.clone(), json!([vee.id, ravi.id]), json!([])));
        for who in [&sita, &john] { w.ok(&who.key, "users.switch", json!({ "org_id": "org_acme" })).await?; }
        let hers = text(&w.ok(&sita.key, "projects.create", json!({ "name": "Site" })).await?, "id");
        let his = text(&w.ok(&john.key, "projects.create", json!({ "name": "Books" })).await?, "id");
        let ask = |what: Value| { let mut params = json!({ "org_id": "org_acme", "team_id": id }); if let (Some(to), Some(from)) = (params.as_object_mut(), what.as_object()) { to.extend(from.clone()); } params };
        // John gives his own project, and nothing else of the team is his to change
        w.ok(&john.key, "orgs.update_team", ask(json!({ "add_projects": [his] }))).await?;
        assert!(sees(&w, &ravi.key, &his).await? && sees(&w, &vee.key, &his).await?);
        for refused in [json!({ "name": "Mine" }), json!({ "add": [john.id] }), json!({ "remove_projects": [his], "task": "x" })] {
            assert_eq!(w.no(&john.key, "orgs.update_team", ask(refused)).await?, "forbidden");
        }
        assert_eq!(w.no(&john.key, "orgs.update_team", ask(json!({ "add_projects": [hers] }))).await?, "invalid_params", "one he may not open");
        w.ok(&john.key, "orgs.update_team", ask(json!({ "remove_projects": [his] }))).await?;
        assert!(!sees(&w, &ravi.key, &his).await?);
        // A lead who is taken out leads nothing; a project that goes leaves the team
        w.ok(&sita.key, "orgs.update_team", ask(json!({ "add_projects": [hers], "remove": [ravi.id] }))).await?;
        w.ok(&sita.key, "projects.unlink", json!({ "id": hers })).await?;
        let team = w.ok(&vee.key, "orgs.get", json!({ "org_id": "org_acme" })).await?["teams"][0].clone();
        assert_eq!((team.get("lead"), team["users"].clone(), team["projects"].clone()), (None, json!([vee.id]), json!([])));
        Ok(())
    })
}

/// The id of a chat says where it was made; a chat with the Assistant is nobody else's
#[test]
fn a_chat_is_named_after_where_it_was_made() -> Result<()> {
    isolated("a_chat_is_named_after_where_it_was_made", |w| async move {
        let [sita, ravi, ..] = acme(&w).await?;
        let design = team(&w, OWNER, "Design", &[&ravi.id]).await?;
        let own = text(&w.ok(&sita.key, "projects.create", json!({ "name": "Mine" })).await?, "id");
        let make = |what: Value| { let (w, key) = (&w, sita.key.clone()); async move { anyhow::Ok(text(&w.ok(&key, "sessions.create", what).await?, "id")) } };
        for (what, start) in [(json!({}), "s_"), (json!({ "project_id": own }), "ps_"), (json!({ "assistant": true }), "as_")] {
            assert!(make(what).await?.starts_with(start), "{start}");
        }
        w.ok(&sita.key, "users.switch", json!({ "org_id": "org_acme" })).await?;
        let work = text(&w.ok(&sita.key, "projects.create", json!({ "name": "Site" })).await?, "id");
        assert!(w.home.join("organisations/org_acme/projects").join(&work).join(".agents/project.json").is_file());
        let of_team = json!({ "share": "members", "members": [design] });
        for (what, start) in [(json!({}), "os_"), (json!({ "project_id": work }), "ops_"), (of_team.clone(), "ots_"), (json!({ "assistant": true }), "oas_")] {
            assert!(make(what).await?.starts_with(start), "{start}");
        }
        assert!(opens(&w, &ravi.key, &make(of_team).await?).await, "a chat made for the team");
        let helper = make(json!({ "assistant": true })).await?;
        assert!(!opens(&w, OWNER, &helper).await);
        assert_eq!(w.no(&sita.key, "sessions.set_header", json!({ "session_id": helper, "share": "org" })).await?, "invalid_params");
        assert_eq!(w.no(&sita.key, "sessions.create", json!({ "assistant": true, "share": "org" })).await?, "invalid_params");
        Ok(())
    })
}

/// Files of an organisation: each user reaches what they have a role in, and the team's record nobody
#[test]
fn the_folders_of_an_organisation_open_by_role() -> Result<()> {
    isolated("the_folders_of_an_organisation_open_by_role", |w| async move {
        let [sita, ravi, john, vee, out] = acme(&w).await?;
        let design = team(&w, OWNER, "Design", &[&ravi.id, &vee.id]).await?;
        let home = w.home.join("organisations/org_acme");
        let path = |at: String| home.join(at).to_string_lossy().into_owned();
        let write = |who: &Person, at: String| { let (w, key, path) = (&w, who.key.clone(), path(at)); async move { w.reply(&key, "fs.write", json!({ "path": path, "text": "x" })).await.is_ok_and(|reply| reply["error"].is_null()) } };
        let read = |who: &Person, at: String| { let (w, key, path) = (&w, who.key.clone(), path(at)); async move { w.reply(&key, "fs.read", json!({ "path": path })).await.is_ok_and(|reply| reply["error"].is_null()) } };
        let rule = || ".agents/rules/gst.md".to_string();
        assert!(write(&sita, rule()).await && !write(&ravi, rule()).await && read(&ravi, rule()).await && read(&vee, rule()).await && !read(&out, rule()).await, "the organisation's");
        let of_team = || format!("teams/{design}/.agents/rules/look.md");
        assert!(write(&ravi, of_team()).await && !write(&vee, of_team()).await && read(&vee, of_team()).await && !read(&john, of_team()).await, "the team's");
        let homes = w.ok(&ravi.key, "projects.list", json!({})).await?["homes"].clone();
        let named: Vec<_> = homes.as_array().into_iter().flatten().map(|home| (text(home, "id"), text(home, "role"))).collect();
        assert_eq!(named, [("org_acme".to_string(), "viewer".to_string()), (design.clone(), "member".into()), (format!("org_acme.{}", ravi.id), "owner".into())]);
        let own = || format!("users/{}/.agents/AGENTS.md", ravi.id);
        assert!(write(&ravi, own()).await && !read(&john, own()).await && !read(&sita, own()).await, "a user's own");
        for who in [OWNER, sita.key.as_str(), ravi.key.as_str()] {
            let file = json!({ "path": path(format!("teams/{design}/team.json")) });
            assert_eq!(w.no(who, "fs.read", file).await?, "forbidden");
        }
        Ok(())
    })
}

/// An agent kept for the organisation works in its chats; the chat keeps its own copy
#[test]
fn a_kept_agent_works_in_a_chat_of_the_organisation() -> Result<()> {
    isolated("a_kept_agent_works_in_a_chat_of_the_organisation", |w| async move {
        let [sita, ravi, ..] = acme(&w).await?;
        let sent = w.model().await?;
        let kept = w.home.join("organisations/org_acme/.agents/agents/accounts/AGENT.md");
        std::fs::create_dir_all(kept.parent().context("folder")?)?;
        std::fs::write(&kept, "---\nname: Bill checker\ndescription: Checks bills\nmodel: mock/writer\n---\nYou check bills.")?;
        for who in [&sita, &ravi] { w.ok(&who.key, "users.switch", json!({ "org_id": "org_acme" })).await?; }
        let chat = w.chat(&ravi.key, None).await?;
        w.ask(&ravi.key, json!({ "session_id": chat, "messages": [{ "role": "user", "content": "Hello" }] })).await?;
        let answer = w.ok(&ravi.key, "agents.run", json!({ "session_id": chat, "name": "accounts", "message": "Is this bill right?" })).await?;
        assert_eq!(answer["answer"], "Noted.");
        assert!(sent.lock().unwrap().last().is_some_and(|body| body.contains("You check bills.")));
        std::fs::remove_file(&kept)?;
        let mine = w.ok(&ravi.key, "agents.list", json!({ "session_id": chat })).await?["agents"].clone();
        assert_eq!((mine[0]["name"].as_str(), mine[0]["description"].as_str()), (Some("accounts"), Some("Bill checker: Checks bills")), "its copy stays with the chat");
        let personal = { w.ok(&ravi.key, "users.switch", json!({ "org_id": null })).await?; w.chat(&ravi.key, None).await? };
        assert_eq!(w.no(&ravi.key, "agents.run", json!({ "session_id": personal, "name": "accounts", "message": "?" })).await?, "agent_not_found");
        Ok(())
    })
}

/// The Assistant's settings are one person's, on all their devices
#[test]
fn the_settings_of_an_assistant_are_its_users() -> Result<()> {
    isolated("the_settings_of_an_assistant_are_its_users", |w| async move {
        let [sita, ravi, ..] = acme(&w).await?;
        assert_eq!(w.ok(&sita.key, "users.assistant", json!({})).await?["settings"], Value::Null);
        let wanted = json!({ "words": "Short answers", "look": { "style": "Cloud" } });
        w.ok(&sita.key, "users.set_assistant", json!({ "settings": wanted })).await?;
        assert_eq!(w.ok(&sita.key, "users.assistant", json!({})).await?["settings"], wanted);
        assert_eq!(w.ok(&ravi.key, "users.assistant", json!({})).await?["settings"], Value::Null);
        assert!(w.home.join("memory/users").join(&sita.id).join("assistant.json").is_file());
        assert_eq!(w.no(&sita.key, "users.set_assistant", json!({ "settings": { "words": "x".repeat(70_000) } })).await?, "too_large");
        Ok(())
    })
}

/// What was made in a chat is read by those the chat was shared with, and changed by its owner only
#[test]
fn an_artifact_goes_with_the_chat_that_was_shared() -> Result<()> {
    isolated("an_artifact_goes_with_the_chat_that_was_shared", |w| async move {
        let [sita, ravi, john, ..] = acme(&w).await?;
        let design = team(&w, OWNER, "Design", &[&sita.id, &ravi.id]).await?;
        let chat = text(&w.ok(&sita.key, "sessions.create", json!({ "org_id": "org_acme" })).await?, "id");
        let save = |chat: &str, key: &str, words: &str| json!({ "session_id": chat, "key": key, "title": "Plan", "type": "document", "extension": "md", "text": words });
        let id = text(&w.ok(&sita.key, "artifacts.save", save(&chat, "m1:0", "one")).await?["artifact"], "id");
        let listed = |who: String| { let w = &w; async move { Ok::<_, anyhow::Error>(w.ok(&who, "artifacts.list", json!({ "org_id": "org_acme" })).await?["total"].clone()) } };
        for who in [OWNER, &ravi.key, &john.key] {
            assert!(listed(who.into()).await? == 0 && w.no(who, "artifacts.get", json!({ "id": id })).await? == "artifact_not_found", "private");
        }
        w.ok(&sita.key, "sessions.set_header", json!({ "session_id": chat, "share": "members", "members": [design] })).await?;
        for who in [OWNER, &ravi.key] {
            assert_eq!((listed(who.into()).await?, w.ok(who, "artifacts.get", json!({ "id": id })).await?["text"].clone()), (json!(1), json!("one")));
        }
        assert_eq!(listed(john.key.clone()).await?, 0, "not in the team");
        // A star is the reader's own; the item is not theirs
        assert_eq!(w.ok(&ravi.key, "artifacts.update", json!({ "id": id, "starred": true })).await?["starred"], true);
        assert_eq!(w.ok(&sita.key, "artifacts.get", json!({ "id": id })).await?["artifact"]["starred"], false);
        for (method, params) in [("artifacts.update", json!({ "id": id, "title": "Mine" })), ("artifacts.delete", json!({ "id": id })), ("artifacts.restore", json!({ "id": id, "version": 1 })), ("artifacts.separate", json!({ "id": id, "version": 1 }))] {
            assert_eq!(w.no(&ravi.key, method, params).await?, "forbidden", "{method}");
        }
        let mut his = save(&chat, "m2:0", "two");
        his["id"] = json!(id);
        assert_eq!(w.ok(&ravi.key, "artifacts.save", his).await?["saved"], "new", "what he makes there is an item of his own");
        // A version from a private chat closes it again
        let private = text(&w.ok(&sita.key, "sessions.create", json!({ "org_id": "org_acme" })).await?, "id");
        let mut more = save(&private, "m1:0", "secret");
        more["id"] = json!(id);
        assert_eq!(w.ok(&sita.key, "artifacts.save", more).await?["saved"], "version");
        assert_eq!(w.no(&ravi.key, "artifacts.get", json!({ "id": id, "version": 1 })).await?, "artifact_not_found");
        Ok(())
    })
}
