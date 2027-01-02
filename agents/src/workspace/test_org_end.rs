use super::*;
use crate::memory::backends::config::StorageConfig;
use crate::memory::directory::{ensure_user, may_open, org_of, save_org, save_user, Member, Org, LOCAL_USER};
use crate::plugins::net;
use serde_json::json;

fn open(user: &str, org: &str) -> Result<()> {
    let mut user = ensure_user(user)?;
    user.active_org = Some(org.into());
    save_user(&user)
}

#[test]
fn a_project_goes_home_with_everything_when_its_organisation_ends() -> Result<()> {
    let Some(kind) = std::env::var("CLUAIZ_ORG_END").ok() else {
        for kind in ["files", "db"] {
            let home = std::env::temp_dir().join(format!("org-end-{}", uuid::Uuid::new_v4().simple()));
            let output = std::process::Command::new(std::env::current_exe()?)
                .args(["workspace::org_end::tests::a_project_goes_home_with_everything_when_its_organisation_ends", "--exact", "--nocapture"])
                .envs([("CLUAIZ_HOME", home.as_os_str()), ("CLUAIZ_PORT", "8011".as_ref()), ("CLUAIZ_ORG_END", kind.as_ref())]).output()?;
            let _ = std::fs::remove_dir_all(&home);
            anyhow::ensure!(output.status.success(), "{kind}: {}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
        return Ok(());
    };
    let env = cluaiz_core::EnvironmentManager::current();
    if kind == "db" {
        std::fs::create_dir_all(&env.global_dir)?;
        let url = format!("sqlite:{}", env.global_dir.join("team.db").to_string_lossy().replace('\\', "/"));
        serde_json::from_value::<StorageConfig>(json!({ "stores": { "db": { "kind": "sql", "url": url } }, "default": { "primary": "db" } }))?.save()?;
    }
    for user in [LOCAL_USER, "u_ann", "u_bob"] { ensure_user(user)?; }
    save_org(&Org { id: "org_team".into(), owner: "u_ann".into(), members: vec![Member::new("u_bob", "member"), Member::new(LOCAL_USER, "member")], ..Default::default() })?;
    save_org(&Org { id: "org_own".into(), owner: LOCAL_USER.into(), ..Default::default() })?;
    let projects = Projects::shared();
    let make = |user: &str, org: &str, name: &str| -> Result<String> { open(user, org)?; Ok(projects.create(user, name, None)?.project.id) };
    let (plan, mine, own) = (make("u_ann", "org_team", "Plan")?, make(LOCAL_USER, "org_team", "Mine")?, make(LOCAL_USER, "org_own", "Own")?);
    let folder = projects.get(&plan)?.unwrap().work_dir;
    std::fs::write(folder.join("notes.txt"), "kept as it is")?;

    // Everything a project can hold
    let session = |id: &str, owner: &str, change: HeaderChange| store_for(id).set_header(id, HeaderChange { owner: Some(Some(owner.into())), project_id: Some(Some(plan.clone())), ..change });
    let chat = |share: &str| HeaderChange { org_id: Some(Some("org_team".into())), share: Some(Some(share.into())), members: Some(vec!["u_bob".into()]), ..Default::default() };
    session("s_ann", "u_ann", chat("members"))?;
    session("s_bob", "u_bob", chat("org"))?;
    session("s_bob/agents/helper", "u_bob", chat("org"))?;
    let of_kind = |kind: &str| HeaderChange { kind: Some(Some(kind.into())), ..Default::default() };
    session("auto_plan_daily", "u_ann", of_kind("automation"))?;
    session("auto_plan_daily/runs/run_1", "u_ann", of_kind("run"))?;
    let kept = [("project_memory", format!("{plan}/facts.md")), ("automation", format!("{plan}/daily.json")), ("automation_run", format!("{plan}/daily/settings.json")), ("agent", "s_bob/agents/helper".to_string())];
    let foreign = format!("{mine}/other.json");
    for (kind, id) in &kept { records::put_native(kind, id, "org_team", "exact \"text\"\n")?; }
    records::put_native("automation", &foreign, "org_team", "mine")?;
    for id in [&mine, &own] { net::save_setting(&format!("$http:{id}"), "shop", "synthetic", &env.config_dir())?; }

    assert_eq!(projects_to_personal("org_team")?, 2);
    assert_eq!(projects_to_personal("org_team")?, 0, "nothing left to do");
    for (id, org) in [(&plan, "org_u_ann"), (&mine, "org_u_owner"), (&own, "org_own")] {
        assert_eq!(projects.get(id)?.unwrap().project.org(), org);
    }
    let role = |user: &str| projects.get(&plan).unwrap().unwrap().project.role(user).unwrap();
    assert_eq!((role("u_ann").as_deref(), role("u_bob"), role(LOCAL_USER)), (Some("owner"), None, None));
    let now = projects.get(&plan)?.unwrap().work_dir;
    assert_eq!(std::fs::read_to_string(now.join("notes.txt"))?, "kept as it is");
    assert!(!folder.exists() && now == Projects::default_root().join(&plan), "its folder is in the workspace");

    let header = |id: &str| store_for(id).header(id).unwrap().unwrap();
    for (id, org) in [("s_ann", "org_u_ann"), ("s_bob", "org_u_bob"), ("s_bob/agents/helper", "org_u_bob"), ("auto_plan_daily", "org_u_ann"), ("auto_plan_daily/runs/run_1", "org_u_ann")] {
        assert_eq!((org_of(&header(id)).as_str(), header(id).project_id.as_ref()), (org, Some(&plan)), "{id}");
        assert!(!may_open(&header(id), LOCAL_USER), "{id}");
    }
    assert!(may_open(&header("s_ann"), "u_bob"), "shared with him by name");
    assert!(may_open(&header("s_bob"), "u_bob") && !may_open(&header("s_bob"), "u_ann"), "a chat never goes to the project's owner");

    if kind == "db" {
        for (kind, id) in &kept {
            let org = if *kind == "agent" { "org_u_bob" } else { "org_u_ann" };
            assert_eq!(records::get_for_org(kind, id, org)?.as_deref(), Some("exact \"text\"\n"), "{kind}");
            assert_eq!(records::get_for_org(kind, id, "org_team")?, None, "{kind}");
        }
        assert_eq!(records::get_for_org("automation", &foreign, "org_u_owner")?.as_deref(), Some("mine"));
    }

    // He was no admin there, so what he could not use must not become usable now that the project is his alone
    let names = |id: &str| net::read_settings(&format!("$http:{id}"), &env.config_dir()).len();
    assert_eq!((names(&mine), names(&own)), (0, 1));
    assert_eq!(projects_to_personal("org_own")?, 1);
    assert_eq!(names(&own), 1, "he was its admin: they stay");
    Ok(())
}
