//! What lies in a project is in the project's organisation, whichever one the user has open.
use crate::{service, Automation};
use anyhow::{anyhow, ensure, Context, Result};
use cluaiz_agents::memory::{directory, store_for};
use cluaiz_api::cep::{extensions, CallCtx};
use cluaiz_cep::{envelope, Principal};
use serde_json::{json, Value};
use std::sync::Arc;

/// Runs the test in a process of its own: the home and the installed extensions are the same for a
/// whole process. True in that process.
fn alone(test: &str) -> Result<bool> {
    if std::env::var_os("CLUAIZ_PROJECT_ORG").is_some() {
        return Ok(true);
    }
    let home = std::env::temp_dir().join(format!("project-org-{}", uuid::Uuid::new_v4().simple()));
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([&format!("test_project_org::{test}"), "--exact", "--nocapture"])
        .env("XDG_DATA_HOME", home.join("data")).env_remove("XDG_CURRENT_DESKTOP")
        .envs([("CLUAIZ_HOME", home.as_os_str()), ("CLUAIZ_PORT", "8011".as_ref()), ("CLUAIZ_PROJECT_ORG", "1".as_ref())])
        .output()?;
    let _ = std::fs::remove_dir_all(&home);
    ensure!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    Ok(false)
}

fn person(user: &str) -> Arc<Principal> {
    Arc::new(if user == directory::LOCAL_USER { Principal::owner() } else { Principal { id: format!("token:{user}"), user: user.into(), owner: false, ..Principal::owner() } })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_only_for_those_who_may_open_its_project() -> Result<()> {
    if !alone("a_run_is_only_for_those_who_may_open_its_project")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    let state = Arc::new(cluaiz_api::boot::boot());
    for user in [directory::LOCAL_USER, "u_ann", "u_bob", "u_vee"] {
        directory::ensure_user(user)?;
    }
    let members = vec![directory::Member::new("u_bob", "member"), directory::Member::new("u_vee", "viewer")];
    directory::save_org(&directory::Org { id: "org_team".into(), name: "Team".into(), owner: "u_ann".into(), members, ..Default::default() })?;
    let call = |user: &'static str, method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, person(user), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    let make = |user: &'static str, name: &'static str| async move {
        let id = call(user, "projects.create", json!({ "name": name })).await?["id"].as_str().context("project")?.to_string();
        anyhow::Ok(id)
    };
    let (mine, anns) = (make(directory::LOCAL_USER, "Mine").await?, make("u_ann", "Secret plan").await?);
    call("u_ann", "users.switch", json!({ "org_id": "org_team" })).await?;
    let teams = make("u_ann", "Teams").await?;
    assert!(call("u_bob", "automations.list", json!({ "project": teams })).await.is_err(), "closed until it is opened");
    call("u_ann", "projects.update", json!({ "id": teams, "revision": 1, "share": "org" })).await?;
    let service = service::get(&state);
    for (run, project) in [("run_aaaa0001", &mine), ("run_aaaa0002", &anns), ("run_aaaa0003", &teams)] {
        let store = service.store_at(project)?;
        store.save("daily", cluaiz_automation::format::Format::Json, r#"{"automation":"cluaiz.automation/1","name":"daily","steps":[{"set":{"value":2}}]}"#)?;
        let record = serde_json::from_value(json!({"run_id":run,"automation":"daily","project":store.project_text(),"project_id":project,"hash":"fixture","status":"failed","trigger":{},"inputs":{},"outputs":null,"error":null,"waiting_for":null,"created_at":chrono::Utc::now().to_rfc3339(),"started_at":null,"finished_at":null,"running_ms":0,"steps_done":0,"task_id":null,"parent":null,"rerun_of":null,"dry_run":false}))?;
        cluaiz_automation::journal::RunDir::create(&service.paths, &record, &json!({}), &json!({}))?;
    }
    for (user, sees) in [(directory::LOCAL_USER, vec![1]), ("u_ann", vec![2, 3]), ("u_bob", vec![3]), ("u_vee", vec![3])] {
        let runs = call(user, "automations.runs", json!({})).await?;
        let mut found: Vec<String> = runs["runs"].as_array().into_iter().flatten().filter_map(|run| run["run_id"].as_str().map(str::to_string)).collect();
        found.sort();
        assert_eq!(found, sees.iter().map(|n| format!("run_aaaa000{n}")).collect::<Vec<_>>(), "{user}");
        for (n, project) in [(1, &mine), (2, &anns), (3, &teams)] {
            let run = format!("run_aaaa000{n}");
            let open = sees.contains(&n);
            assert_eq!(call(user, "automations.run_get", json!({ "run_id": run })).await.is_ok(), open, "{user} {run}");
            assert_eq!(call(user, "automations.list", json!({ "project": project })).await.is_ok(), open, "{user} {project}");
            for (method, params) in [("automations.fix", json!({ "run_id": run })), ("automations.rerun_from", json!({ "run_id": run, "from": "x" })), ("automations.run", json!({ "name": "daily", "project": project }))] {
                if open { continue; }
                let refused = call(user, method, params).await.unwrap_err().to_string();
                assert!(refused.contains("there is no") && !refused.contains("Secret"), "{user} {method}: {refused}");
            }
        }
    }
    let refused = call("u_vee", "automations.run", json!({ "name": "daily", "project": teams })).await.unwrap_err().to_string();
    assert!(refused.contains("forbidden"), "a viewer starts nothing: {refused}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_of_who_saved_the_automation_and_names_who_started_it() -> Result<()> {
    if !alone("a_run_is_of_who_saved_the_automation_and_names_who_started_it")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    let state = Arc::new(cluaiz_api::boot::boot());
    for user in [directory::LOCAL_USER, "u_ann", "u_bob"] {
        directory::ensure_user(user)?;
    }
    directory::save_org(&directory::Org { id: "org_team".into(), name: "Team".into(), owner: "u_ann".into(), members: vec![directory::Member::new("u_bob", "member")], ..Default::default() })?;
    let call = |user: &'static str, method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, person(user), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    call("u_ann", "users.switch", json!({ "org_id": "org_team" })).await?;
    let project = call("u_ann", "projects.create", json!({ "name": "Teams" })).await?["id"].as_str().context("project")?.to_string();
    call("u_ann", "projects.update", json!({ "id": project, "revision": 1, "share": "org" })).await?;
    let automation = json!({ "automation": "cluaiz.automation/1", "name": "daily", "on": [{ "schedule": "0 9 * * *" }], "steps": [{ "set": { "value": 2 } }] });
    let saved = call("u_ann", "automations.save", json!({ "project": project, "automation": automation, "permissions_confirmed": true })).await?;
    assert_eq!(saved["automation"]["made_by"], "u_ann", "{saved}");
    let service = service::get(&state);
    let store = service.store_at(&project)?;
    assert!(!std::fs::read_to_string(store.find("daily")?.context("file")?.path)?.contains("u_ann"), "never in the file");

    // Once by another member, once by its trigger
    let started = call("u_bob", "automations.run", json!({ "name": "daily", "project": project })).await?;
    let task = started["task"]["task_id"].as_str().context("task")?.to_string();
    state.cep.shared().tasks.result("token:u_bob", &task, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
    let crate::triggers::Fired::Started(fired) = crate::triggers::fire(&service, &project, "daily", "schedule_0", json!({})).await else { anyhow::bail!("not started") };
    let task = fired.task["task_id"].as_str().context("task")?.to_string();
    state.cep.shared().tasks.result("user:u_ann", &task, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
    assert!(state.cep.shared().tasks.result("owner", &task, 0).await.is_err(), "not the machine's own user's task");
    for (run, made_by) in [(started["run_id"].as_str().context("run")?, json!("u_bob")), (fired.run_id.as_str(), Value::Null)] {
        let kept = call("u_bob", "automations.run_get", json!({ "run_id": run })).await?;
        assert_eq!((&kept["run"]["owner"], &kept["run"]["made_by"]), (&json!("u_ann"), &made_by), "{kept}");
        let record = cluaiz_automation::journal::find_run(&service.paths, run)?.context("record")?;
        let session = store_for(&crate::runs::run_session(&record.key())).header(&crate::runs::run_session(&record.key()))?.context("session")?;
        assert_eq!(directory::owner_of(&session), "u_ann");
        assert!(!directory::may_open(&session, directory::LOCAL_USER), "not the machine's own user's, only because it is on this machine");
    }

    // Its steps act for the same user
    let info = |user: Option<&str>| cluaiz_automation::host::RunInfo { automation: "daily".into(), project: project.clone(), project_id: Some(project.clone()), run_id: "run".into(), user: user.map(str::to_string), permissions: json!({}), folder: None, files: None };
    for (known, acts_for) in [(Some("u_bob"), "u_bob"), (None, "u_ann")] {
        let principal = crate::engine::principal(&info(known), std::path::Path::new("."));
        assert_eq!((principal.user.as_str(), principal.owner), (acts_for, false));
    }

    // Saved again by another member, the next runs are that member's
    call("u_bob", "automations.save", json!({ "project": project, "automation": automation, "permissions_confirmed": true, "overwrite": true })).await.unwrap_err();
    store.set_settings("daily", &json!({ "enabled": true, "made_by": "u_bob" }))?;
    assert_eq!(service.saver(&project, "daily")?, "u_bob");
    Ok(())
}

/// The default workspace is no project: what lies in it is the machine's own user's
#[tokio::test(flavor = "multi_thread")]
async fn without_a_project_only_the_own_user_reaches_the_default_workspace() -> Result<()> {
    if !alone("without_a_project_only_the_own_user_reaches_the_default_workspace")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    let state = Arc::new(cluaiz_api::boot::boot());
    for user in [directory::LOCAL_USER, "u_ann"] {
        directory::ensure_user(user)?;
    }
    let call = |user: &'static str, method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, person(user), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    let automation = json!({ "automation": "cluaiz.automation/1", "name": "mine", "on": [{ "tool": { "description": "Mine" } }], "steps": [{ "set": { "value": 2 } }] });
    let save = json!({ "automation": automation, "permissions_confirmed": true });
    call(directory::LOCAL_USER, "automations.save", save.clone()).await?;
    let ask = [("automations.list", json!({})), ("automations.get", json!({ "name": "mine" })), ("automations.run", json!({ "name": "mine" })), ("automations.delete", json!({ "name": "mine" })),
        ("automations.runs", json!({ "personal": true })), ("automations.save", save)];
    for (method, params) in ask {
        let refused = call("u_ann", method, params).await.unwrap_err().to_string();
        assert!(refused.contains("project_not_found"), "{method}: {refused}");
    }
    let offered = |user: Option<&'static str>| { let state = state.clone(); async move { extensions::tools(&state, user).await.len() } };
    assert_eq!((offered(Some(directory::LOCAL_USER)).await, offered(None).await, offered(Some("u_ann")).await), (1, 1, 0), "own chats, MCP clients, another user's chats");
    let as_tool = |user: &str| extensions::call_tool(&state, "automation.mine", Default::default(), extensions::Caller { kind: "chat", chat_id: None, user: Some(user.into()), confirmed: true }).context("no such tool");
    assert!(as_tool("u_ann")?.await.is_err());
    assert!(as_tool(directory::LOCAL_USER)?.await.is_ok());
    assert_eq!(call(directory::LOCAL_USER, "automations.list", json!({})).await?["automations"][0]["name"], "mine", "still there");
    Ok(())
}

/// A copy of records names the organisation of each one; the project the automation lies in decides
/// whether that is true, both for its definition and for what it kept between runs
#[test]
fn a_copy_refuses_an_automation_of_another_organisation() -> Result<()> {
    if !alone("a_copy_refuses_an_automation_of_another_organisation")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    let state = Arc::new(cluaiz_api::boot::boot());
    directory::ensure_user(directory::LOCAL_USER)?;
    let project = cluaiz_agents::workspace::projects::Projects::shared().create(directory::LOCAL_USER, "Mine", None)?.project.id;
    let store = service::get(&state).store_at(&project)?;
    let text = r#"{"automation":"cluaiz.automation/1","name":"daily","steps":[{"set":{"value":2}}]}"#;
    store.save("daily", cluaiz_automation::format::Format::Json, text)?;
    store.set_settings("daily", &json!({ "enabled": true }))?;
    let local = cluaiz_agents::workspace::record_copy::projects(None)?;
    for kind in ["automation", "automation_run"] {
        let mut rows = crate::record_copy::rows(kind, &local)?.context("rows")?;
        ensure!(!rows.is_empty() && rows.iter().all(|(_, org, _)| org == "org_u_owner"), "{kind}: {rows:?}");
        ensure!(crate::record_copy::restore(kind, &local, &rows)?);
        rows.iter_mut().for_each(|(_, org, body)| (*org, *body) = ("org_other".into(), "{}".into()));
        let refused = crate::record_copy::restore(kind, &local, &rows).unwrap_err().to_string();
        assert!(refused.contains("Invalid automation owner"), "{kind}: {refused}");
    }
    assert_eq!((store.settings("daily")?["enabled"].clone(), store.find("daily")?.context("file")?.automation.is_ok()), (json!(true), true), "nothing was replaced");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_automation_stays_in_its_projects_organisation() -> Result<()> {
    if !alone("an_automation_stays_in_its_projects_organisation")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    directory::ensure_user(directory::LOCAL_USER)?;
    let state = Arc::new(cluaiz_api::boot::boot());
    let call = |method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, Arc::new(Principal::owner()), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    let make = |name: &'static str| async move {
        let id = call("projects.create", json!({ "name": name })).await?["id"].as_str().context("project")?.to_string();
        let automation = json!({ "automation": "cluaiz.automation/1", "name": "daily", "steps": [{ "set": { "value": 2 } }] });
        call("automations.save", json!({ "project": id, "automation": automation, "permissions_confirmed": true })).await?;
        anyhow::Ok(id)
    };
    let shared = state.cep.shared().clone();
    let run = |project: String| {
        let shared = shared.clone();
        async move {
            let started = call("automations.run", json!({ "name": "daily", "project": project })).await?;
            let task = started["task"]["task_id"].as_str().context("task")?.to_string();
            let done = shared.tasks.result("owner", &task, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
            ensure!(done["status"] == "succeeded", "{done}");
            anyhow::Ok(())
        }
    };
    let mine = make("Mine").await?;
    run(mine.clone()).await?;
    call("orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
    call("users.switch", json!({ "org_id": "org_team" })).await?;
    run(mine.clone()).await.context("Personal's automation while the team is open")?;
    let chat = call("sessions.create", json!({ "project_id": mine })).await?;
    assert_eq!(chat["org_id"], "org_u_owner", "a chat made in Personal's project: {chat}");
    let teams = make("Teams").await?;
    run(teams.clone()).await?;
    call("users.switch", json!({ "org_id": "org_u_owner" })).await?;
    run(teams.clone()).await.context("the team's automation while Personal is open")?;
    for (project, org) in [(mine, "org_u_owner"), (teams, "org_team")] {
        let found = call("projects.get", json!({ "id": project })).await?;
        assert_eq!((&found["owner"], &found["org_id"]), (&json!("u_owner"), &json!(org)));
        let runs = call("automations.runs", json!({ "project": project })).await?;
        assert_eq!(runs["runs"].as_array().map(Vec::len), Some(2), "{runs}");
        let id = crate::runs::automation_session(&service::get(&state).store_at(&project)?.scope_text(), "daily");
        assert_eq!(directory::org_of(&store_for(&id).header(&id)?.context("session")?), org);
    }
    Ok(())
}

/// The file goes as `mode` says; the bin is the one of the test's home
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_automation_goes_as_asked_and_can_be_put_back() -> Result<()> {
    if !alone("a_deleted_automation_goes_as_asked_and_can_be_put_back")? { return Ok(()); }
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    let state = Arc::new(cluaiz_api::boot::boot());
    for user in [directory::LOCAL_USER, "u_ann"] { directory::ensure_user(user)?; }
    let call = |user: &'static str, method: &'static str, params: Value| {
        let ctx = CallCtx { state: state.clone(), remote: false };
        let answer = state.cep.invoke(ctx, person(user), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default());
        async move { answer.await.map_err(|e| anyhow!("{method}: {e:?}")) }
    };
    let bin = cluaiz_core::EnvironmentManager::current().global_dir.join("data/Trash");
    std::fs::create_dir_all(&bin)?;
    let automation = json!({ "automation": "cluaiz.automation/1", "name": "daily", "steps": [{ "set": { "value": 2 } }] });
    let mut places = Vec::new();
    for user in [directory::LOCAL_USER, "u_ann"] {
        let id = call(user, "projects.create", json!({ "name": user })).await?["id"].as_str().context("project")?.to_string();
        service::get(&state).store_at(&id)?.save("daily", cluaiz_automation::format::Format::Json, &automation.to_string())?;
        let file = service::get(&state).store_at(&id)?.dir().join("daily.json");
        ensure!(file.is_file());
        places.push((id, file));
    }
    let delete = |user: &'static str, project: &str, mode: Value| {
        let mut params = json!({ "name": "daily", "project": project });
        if !mode.is_null() { params["mode"] = mode; }
        call(user, "automations.delete", params)
    };
    let (mine, file) = &places[0];
    ensure!(delete("u_owner", mine, json!("ask")).await.is_err() && file.is_file());
    if cfg!(target_os = "linux") {
        for mode in [json!("bin"), Value::Null] {
            assert_eq!(delete("u_owner", mine, mode).await?["went"], "bin");
            assert_eq!(call("u_owner", "automations.list", json!({ "project": mine })).await?["automations"], json!([]));
            std::fs::rename(bin.join("files/daily.json"), file)?;
            std::fs::remove_file(bin.join("info/daily.json.trashinfo"))?;
            let found = call("u_owner", "automations.get", json!({ "name": "daily", "project": mine })).await?;
            assert_eq!(found["automation"]["enabled"], false, "{found}");
        }
    }
    assert_eq!(delete("u_owner", mine, json!("permanent")).await?["went"], "permanent");
    ensure!(!file.exists());
    let (anns, file) = &places[1];
    let refused = delete("u_ann", anns, json!("bin")).await.unwrap_err().to_string();
    ensure!(refused.contains("no_bin") && file.is_file(), "{refused}");
    Ok(())
}
