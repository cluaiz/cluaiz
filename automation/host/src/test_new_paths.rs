//! Which places a run may write to (`folders`): saved with `automations.save`, run with `automations.run`,
//! written by the real `fs.write`. A confirmed path may not exist yet, and a link never sends it elsewhere.
use crate::{
    service::{self, Launch},
    Automation,
};
use anyhow::{anyhow, ensure, Context, Result};
use cluaiz_agents::{memory::directory, workspace::projects::Projects};
use cluaiz_api::{
    cep::{extensions, CallCtx},
    AppState,
};
use cluaiz_cep::{envelope, Principal};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const NAME: &str = "test_new_paths::a_confirmed_path_is_granted_only_where_it_led";

struct World {
    state: Arc<AppState>,
    owner: Arc<Principal>,
    project: String,
    inside: PathBuf,
    outside: PathBuf,
}
impl World {
    async fn get(&self, method: &str, params: Value) -> Result<Value> {
        let Value::Object(params) = params else { unreachable!() };
        let ctx = CallCtx { state: self.state.clone(), remote: false };
        let answer = self.state.cep.invoke(ctx, self.owner.clone(), method, params, envelope::Meta::default()).await;
        answer.map_err(|e| anyhow!("{method}: {e:?}"))
    }
    /// The path comes with each run, so only `folder` is confirmed
    fn automation(name: &str, folder: &Path, scopes: Value) -> Value {
        json!({"automation":"cluaiz.automation/1","name":name,"inputs":{"path":{"type":"string"}},
            "permissions":{"methods":["fs.write"],"folders":[folder],"scopes":scopes},
            "steps":[{"call":"fs.write","with":{"path":"${{ inputs.path }}","text":"hello"}}]})
    }
    async fn save(&self, name: &str, folder: &Path) -> Result<()> {
        self.save_as(name, folder, json!({})).await.map(|_| ())
    }
    async fn save_as(&self, name: &str, folder: &Path, more: Value) -> Result<Value> {
        let automation = Self::automation(name, folder, json!(["write"]));
        let mut params = json!({"project":self.project,"automation":automation,"permissions_confirmed":true});
        params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        self.get("automations.save", params).await
    }
    /// The answer of a method that must ask the user first: its reason, and where links lead
    async fn asks(&self, method: &str, params: Value) -> Result<(String, Value)> {
        let Value::Object(params) = params else { unreachable!() };
        let ctx = CallCtx { state: self.state.clone(), remote: false };
        let answer = self.state.cep.invoke(ctx, self.owner.clone(), method, params, envelope::Meta::default()).await;
        let error = answer.err().with_context(|| format!("{method} did not ask"))?;
        ensure!(error.kind() == Some("permissions_unconfirmed"), "{error:?}");
        println!("asks: {}", error.message);
        Ok((error.message, error.data.unwrap_or_default()["folders_lead_to"].clone()))
    }
    fn named(&self, name: &str) -> Value {
        json!({"name":name,"project":self.project})
    }
    fn store(&self) -> Result<cluaiz_automation::store::Store> {
        Ok(service::get(&self.state).store_at(&self.project)?)
    }
    async fn ended(&self, task: &Value) -> Result<Value> {
        let id = task["task_id"].as_str().context("task")?;
        self.state.cep.shared().tasks.result("owner", id, 20_000).await.map_err(|e| anyhow!("{e:?}"))
    }
    async fn run(&self, name: &str, path: &Path) -> Result<Value> {
        let started = self.get("automations.run", json!({"name":name,"project":self.project,"inputs":{"path":path}})).await?;
        self.ended(&started["task"]).await
    }
    async fn writes(&self, name: &str, path: &Path) -> Result<()> {
        let done = self.run(name, path).await?;
        ensure!(done["status"] == "succeeded" && std::fs::read_to_string(path)? == "hello", "{}: {done}", path.display());
        Ok(())
    }
    async fn refused(&self, name: &str, path: &Path, why: &str) -> Result<()> {
        // Refused before it starts, or by the step
        let said = match self.run(name, path).await {
            Ok(done) if done["status"] == "succeeded" => return Err(anyhow!("{}: {done}", path.display())),
            Ok(done) => done["error"]["message"].as_str().unwrap_or_default().to_owned(),
            Err(error) => error.to_string(),
        };
        println!("{} -> {said}", path.display());
        ensure!(said.contains(why), "{}: {said}", path.display());
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_path_is_granted_only_where_it_led() -> Result<()> {
    let Some(root) = std::env::var_os("CLUAIZ_PATHTEST_ROOT").map(PathBuf::from) else {
        // A process of its own: the home and the installed extensions are the same for a whole process
        let root = std::env::temp_dir().join(format!("pathtest-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("home/config"))?;
        // The folder for temporary files is a link on macOS, and a place behind a link is asked about
        #[cfg(unix)]
        let root = root.canonicalize()?;
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([NAME, "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", root.join("home"))
            .env("CLUAIZ_PORT", "8011")
            .env("CLUAIZ_PATHTEST_ROOT", &root)
            .output()?;
        let _ = std::fs::remove_dir_all(&root);
        let out = String::from_utf8_lossy(&output.stdout);
        println!("{out}");
        ensure!(output.status.success() && out.contains("1 passed"), "{}", String::from_utf8_lossy(&output.stderr));
        return Ok(());
    };
    ensure!(extensions::install(vec![Arc::new(Automation)]));
    directory::ensure_user(directory::LOCAL_USER)?;
    let state = Arc::new(cluaiz_api::boot::boot());
    let project = Projects::shared().create("u_owner", "work", None)?;
    // The other caller below may use this project: it is opened to its organisation, and they are in it
    let mut personal = directory::org(&project.project.org())?.context("organisation of the project")?;
    personal.members.push(directory::Member::new("u_token_bot", "member"));
    directory::save_org(&personal)?;
    Projects::shared().change(&project.project.id, project.project.revision, cluaiz_agents::workspace::projects::Change { share: Some("org".into()), ..Default::default() })?;
    let (inside, outside) = (root.join("inside"), root.join("outside"));
    std::fs::create_dir_all(&inside)?;
    std::fs::create_dir_all(&outside)?;
    // The test's folder itself may be under a link or have a short name (`/tmp` on macOS, `RUNNER~1`)
    let (inside, outside) = (plain(&inside)?, plain(&outside)?);
    let w = World { state, owner: Arc::new(Principal::owner()), project: project.project.id.clone(), inside, outside };

    // Every case runs, so one failure does not hide the next
    let mut failed = Vec::new();
    let mut case = |name: &str, result: Result<()>| {
        println!("{} {name}", if result.is_ok() { "ok" } else { "FAILED" });
        failed.extend(result.err().map(|e| format!("{name}: {e:#}")));
    };
    case("a new file", new_file(&w).await);
    case("beside a new file", beside(&w).await);
    case("a new folder", new_folder(&w).await);
    case("read only", read_only(&w).await);
    case("a link made after the save", link_after(&w).await);
    case("a link moved onto a confirmed path", link_moved(&w).await);
    case("a confirmed link", confirmed_link(&w).await);
    case("an unsaved run through a link", unsaved_link(&w).await);
    case("another caller's approval", other_caller(&w).await);
    case("no kept place", no_place(&w).await);
    case("a scheduled automation that waits", waiting(&w).await);
    case("places written in a file", written_places(&w).await);
    case("a project with a new name", renamed_project(&w).await);
    #[cfg(unix)]
    {
        case("a dangling link", dangling_link(&w).await);
        case("a link to an outside file", outside_link(&w).await);
    }
    #[cfg(windows)]
    case("one folder in many spellings", spellings(&w).await);
    ensure!(failed.is_empty(), "{}", failed.join("\n"));
    Ok(())
}

fn plain(path: &Path) -> Result<PathBuf> {
    Ok(cluaiz_api::cep::roots::display(&path.canonicalize()?).into())
}

async fn new_file(w: &World) -> Result<()> {
    let file = w.inside.join("new.txt");
    w.save("new-file", &file).await?;
    ensure!(!file.exists());
    w.writes("new-file", &file).await?;
    std::fs::write(&file, "older")?;
    w.writes("new-file", &file).await
}

async fn beside(w: &World) -> Result<()> {
    let file = w.inside.join("one.txt");
    w.save("one-file", &file).await?;
    let others = [w.inside.join("two.txt"), w.inside.join("one.txt.bak"), w.inside.clone(), w.outside.join("one.txt")];
    for other in others {
        w.refused("one-file", &other, "roots").await?;
        ensure!(!other.is_file(), "{}", other.display());
    }
    ensure!(!file.exists());
    Ok(())
}

async fn new_folder(w: &World) -> Result<()> {
    let folder = w.inside.join("new");
    w.save("new-folder", &folder).await?;
    // Before the folder exists, and after
    for _ in 0..2 {
        w.refused("new-folder", &folder.join("../other/c.txt"), "roots").await?;
        w.refused("new-folder", &w.inside.join("newer/c.txt"), "roots").await?;
        w.writes("new-folder", &folder.join("a.txt")).await?;
    }
    w.writes("new-folder", &folder.join("deep/b.txt")).await?;
    ensure!(!w.inside.join("other").exists() && !w.inside.join("newer").exists());
    Ok(())
}

/// `automations.save` adds the scope a step needs, so this run is started with the permissions of an older file
async fn read_only(w: &World) -> Result<()> {
    let file = w.inside.join("read-only.txt");
    let automation = World::automation("read-only", &file, json!(["read"]));
    let service = service::get(&w.state);
    let launch = Launch {
        permissions: automation["permissions"].clone(),
        automation,
        project: w.store()?.project_text(),
        inputs: json!({"path":file}),
        trigger: json!({"kind":"manual"}),
        dry_run: false,
        mocks: Default::default(),
        mode: "queue".into(),
        principal: "owner".into(),
        parent: Value::Null,
        folder: None,
        owner: None,
        made_by: None,
    };
    let launched = service.launch(service.runner(service.snapshot().await), launch).map_err(|e| anyhow!("{e:?}"))?;
    let done = w.ended(&launched.task).await?;
    println!("read only -> {}", done["error"]["message"]);
    ensure!(done["status"] != "succeeded" && done["error"].to_string().contains("write"), "{done}");
    ensure!(!file.exists());
    Ok(())
}

/// A folder link; on Windows a junction, which needs no rights
fn link(target: &Path, at: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at)?;
    #[cfg(windows)]
    ensure!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([at, target]).output()?.status.success());
    Ok(())
}
fn unlink(at: &Path) -> Result<()> {
    Ok(if cfg!(windows) { std::fs::remove_dir(at)? } else { std::fs::remove_file(at)? })
}

async fn link_after(w: &World) -> Result<()> {
    let folder = w.inside.join("later");
    w.save("later", &folder).await?;
    w.writes("later", &folder.join("a.txt")).await?;
    std::fs::remove_dir_all(&folder)?;
    link(&w.outside, &folder)?;
    w.refused("later", &folder.join("b.txt"), "now leads to").await?;
    ensure!(!w.outside.join("b.txt").exists(), "written outside");
    // The place is a folder again: nothing is asked
    unlink(&folder)?;
    w.writes("later", &folder.join("c.txt")).await
}

/// No `fs.*` method makes a link, but `fs.rename` moves one
async fn link_moved(w: &World) -> Result<()> {
    let (boxed, target) = (w.inside.join("box"), w.inside.join("box/target"));
    std::fs::create_dir_all(&boxed)?;
    w.save("moved", &target).await?;
    link(&w.outside, &boxed.join("link"))?;
    let mover = json!({"automation":"cluaiz.automation/1","name":"mover",
        "permissions":{"methods":["fs.rename"],"folders":[boxed],"scopes":["write"]},
        "steps":[{"call":"fs.rename","with":{"from":boxed.join("link"),"to":target}}]});
    w.get("automations.save", json!({"automation":mover,"project":w.project,"permissions_confirmed":true})).await?;
    let started = w.get("automations.run", w.named("mover")).await?;
    let done = w.ended(&started["task"]).await?;
    ensure!(done["status"] == "succeeded" && std::fs::symlink_metadata(&target)?.file_type().is_symlink(), "{done}");
    w.refused("moved", &target.join("b.txt"), "now leads to").await?;
    ensure!(!w.outside.join("b.txt").exists(), "written outside");
    Ok(())
}

async fn confirmed_link(w: &World) -> Result<()> {
    let (folder, real, other) = (w.inside.join("shortcut"), w.outside.join("real"), w.outside.join("other"));
    std::fs::create_dir_all(&real)?;
    std::fs::create_dir_all(&other)?;
    link(&real, &folder)?;
    // A yes that did not show the place is not a yes to it
    let whole = json!({"automation":World::automation("shortcut", &folder, json!(["write"])),"project":w.project,"permissions_confirmed":true});
    let (said, leads) = w.asks("automations.save", whole).await?;
    let place = leads.as_object().and_then(|l| l.values().next()).and_then(Value::as_str).context("place")?.to_owned();
    ensure!(said.contains("shortcut` leads to") && said.contains(&place) && place.ends_with("real"), "{said} {leads}");
    ensure!(w.save_as("shortcut", &folder, json!({"folders_lead_to":{"x":"y"}})).await.is_err());
    w.save_as("shortcut", &folder, json!({"folders_lead_to":leads})).await?;
    w.writes("shortcut", &folder.join("a.txt")).await?;
    ensure!(real.join("a.txt").is_file());

    unlink(&folder)?;
    link(&other, &folder)?;
    w.refused("shortcut", &folder.join("b.txt"), "when you allowed it").await?;
    let (said, leads) = w.asks("automations.enable", w.named("shortcut")).await?;
    ensure!(said.contains("now leads to") && said.contains("real") && said.contains("other"), "{said}");
    let mut yes = w.named("shortcut");
    yes["permissions_confirmed"] = json!(true);
    yes["folders_lead_to"] = leads;
    w.get("automations.enable", yes).await?;
    w.writes("shortcut", &folder.join("b.txt")).await?;
    ensure!(other.join("b.txt").is_file() && !real.join("b.txt").exists());
    Ok(())
}

async fn unsaved_link(w: &World) -> Result<()> {
    let folder = w.inside.join("unsaved");
    link(&w.outside.join("real"), &folder)?;
    let path = folder.join("unsaved.txt");
    let automation = World::automation("unsaved", &folder, json!(["write"]));
    let mut params = json!({"automation":automation,"project":w.project,"permissions_confirmed":true,"inputs":{"path":path}});
    let (_, leads) = w.asks("automations.run", params.clone()).await?;
    ensure!(!path.exists());
    params["folders_lead_to"] = leads;
    let done = w.ended(&w.get("automations.run", params).await?["task"]).await?;
    ensure!(done["status"] == "succeeded" && path.is_file(), "{done}");
    Ok(())
}

/// A caller who is not the user: the approval names path and place, and is worth nothing for another place
async fn other_caller(w: &World) -> Result<()> {
    let (folder, real, other) = (w.inside.join("asked"), w.outside.join("real"), w.outside.join("other"));
    link(&real, &folder)?;
    let params = json!({"automation":World::automation("asked", &folder, json!(["write"])),"project":w.project,"permissions_confirmed":true});
    let who = Arc::new(Principal { id: "token:bot".into(), user: "u_token_bot".into(), owner: false, ..Principal::owner() });
    let save = |approval: Option<String>| {
        let ctx = CallCtx { state: w.state.clone(), remote: false };
        let meta = envelope::Meta { approval, ..Default::default() };
        w.state.cep.invoke(ctx, who.clone(), "automations.save", params.as_object().unwrap().clone(), meta)
    };
    let approvals = &w.state.cep.shared().approvals;
    let asked = |answer: Result<Value, cluaiz_cep::CepError>, place: &Path| -> Result<String> {
        let error = answer.err().context("saved without a question")?;
        let id = error.data.context("data")?["approval_id"].as_str().context("approval")?.to_owned();
        let text = approvals.target(&id).context("target")?;
        println!("approval: {text}");
        let says = format!("asked` leads to `{}`", place.display());
        ensure!(text.contains(&says) && w.store()?.find("asked")?.is_none(), "{text}");
        approvals.decide(&id, true, None).map_err(|e| anyhow!("{e:?}"))?;
        Ok(id)
    };
    let first = asked(save(None).await, &real)?;
    unlink(&folder)?;
    link(&other, &folder)?;
    let second = asked(save(Some(first)).await, &other)?;
    save(Some(second)).await.map_err(|e| anyhow!("{e:?}"))?;
    w.writes("asked", &folder.join("d.txt")).await?;
    ensure!(other.join("d.txt").is_file() && !real.join("d.txt").exists());
    Ok(())
}

/// Saved before places were kept: asked once more, and only when it has folders
async fn no_place(w: &World) -> Result<()> {
    let folder = w.inside.join("old");
    w.save("old", &folder).await?;
    let plain = json!({"automation":"cluaiz.automation/1","name":"plain","on":[{"schedule":"0 9 * * *"}],"steps":[{"call":"models.list"}]});
    w.get("automations.save", json!({"automation":plain,"project":w.project,"permissions_confirmed":true})).await?;
    let store = w.store()?;
    let mut settings = store.settings("old")?;
    ensure!(settings["permissions"].as_object_mut().context("permissions")?.remove("folders_resolved").is_some());
    store.set_settings("old", &settings)?;
    ensure!(store.settings("plain")?["permissions"].get("folders_resolved").is_none());
    let done = w.ended(&w.get("automations.run", w.named("plain")).await?["task"]).await?;
    ensure!(done["status"] == "succeeded", "{done}");

    w.refused("old", &folder.join("a.txt"), "was not kept").await?;
    w.asks("automations.enable", w.named("old")).await?;
    let mut yes = w.named("old");
    yes["permissions_confirmed"] = json!(true);
    w.get("automations.enable", yes).await?;
    w.writes("old", &folder.join("a.txt")).await
}

/// After an update the triggers of an automation with folders wait for the yes, and `automations.list` says
/// so. One without folders goes on
async fn waiting(w: &World) -> Result<()> {
    let (service, store) = (service::get(&w.state), w.store()?);
    let folder = w.inside.join("daily");
    let daily = |name: &str, step: Value| json!({"automation":"cluaiz.automation/1","name":name,"on":[{"schedule":"0 9 * * *"}],"steps":[step]});
    let write = json!({"call":"fs.write","with":{"path":folder.join("a.txt"),"text":"hello"}});
    for automation in [daily("daily", write), daily("no-folder", json!({"call":"models.list"}))] {
        w.get("automations.save", json!({"automation":automation,"project":w.project,"permissions_confirmed":true})).await?;
    }
    let shown = || async {
        let list = w.get("automations.list", json!({"project":w.project})).await?;
        let of = |name: &str| -> Result<Value> {
            let one = list["automations"].as_array().context("list")?.iter().find(|a| a["name"] == name).context("listed")?;
            Ok(one["triggers"][0].clone())
        };
        anyhow::Ok((of("daily")?, of("no-folder")?))
    };
    let (daily, plain) = shown().await?;
    ensure!(daily["status"] == "active" && plain["status"] == "active", "{daily} {plain}");

    // As an earlier version left the settings, and the Engine starts again
    let mut settings = store.settings("daily")?;
    settings["permissions"].as_object_mut().context("permissions")?.remove("folders_resolved");
    store.set_settings("daily", &settings)?;
    let before = store.settings("no-folder")?;
    crate::triggers::sync_all(&service, true).await;
    let (daily, plain) = shown().await?;
    println!("waits: {daily}");
    ensure!(daily["status"] == "waiting_for_permission" && daily.get("next_at").is_none(), "{daily}");
    ensure!(daily["message"].as_str().is_some_and(|m| m.contains("confirm the folders") && m.contains("daily")), "{daily}");
    ensure!(plain["status"] == "active" && plain["next_at"].is_string() && plain.get("message").is_none(), "{plain}");
    w.get("automations.enable", w.named("no-folder")).await?;
    ensure!(store.settings("no-folder")?["permissions"] == before["permissions"], "asked or changed without folders");
    let mut yes = w.named("daily");
    yes["permissions_confirmed"] = json!(true);
    w.get("automations.enable", yes).await?;
    ensure!(shown().await?.0["status"] == "active");

    // The folder becomes a link while the trigger listens: no run starts, and the list says why
    link(&w.outside, &folder)?;
    let fired = crate::triggers::fire(&service, &w.project, "daily", "schedule_0", json!({})).await;
    ensure!(matches!(fired, crate::triggers::Fired::Failed(_)), "started");
    let (daily, _) = shown().await?;
    println!("no run: {daily}");
    ensure!(daily["last_error"]["message"].as_str().is_some_and(|m| m.contains("now leads to")), "{daily}");
    ensure!(!w.outside.join("a.txt").exists());
    Ok(())
}

/// The place comes from the disk at the user's yes, never from the text of an automation
async fn written_places(w: &World) -> Result<()> {
    let folder = w.inside.join("told");
    let mut automation = World::automation("told", &folder, json!(["write"]));
    automation["permissions"]["folders_resolved"] = json!({folder.to_string_lossy():w.outside});
    let params = json!({"automation":automation,"project":w.project,"permissions_confirmed":true});
    if let Err(error) = w.get("automations.save", params).await {
        println!("in a file: {}", error.to_string().chars().take(200).collect::<String>());
        ensure!(w.store()?.find("told")?.is_none());
        return Ok(());
    }
    link(&w.outside, &folder)?;
    w.refused("told", &folder.join("b.txt"), "now leads to").await
}

/// Paths relative to the project go with it when it gets another name, and not when a link takes its place
async fn renamed_project(w: &World) -> Result<()> {
    let projects = Projects::shared();
    let made = projects.create("u_owner", "first", None)?;
    let w = World { state: w.state.clone(), owner: w.owner.clone(), project: made.project.id.clone(), inside: made.work_dir.clone(), outside: w.outside.clone() };
    w.save("relative", Path::new("./notes")).await?;
    let started = w.run("relative", Path::new("./notes/a.txt")).await?;
    ensure!(started["status"] == "succeeded", "{started}");
    let now = projects.update(&w.project, made.project.revision, Some("second"), None)?;
    ensure!(now.work_dir != made.work_dir && !made.work_dir.exists());
    let done = w.run("relative", Path::new("./notes/b.txt")).await?;
    ensure!(done["status"] == "succeeded" && now.work_dir.join("notes/b.txt").is_file(), "{done}");

    let away = w.outside.join("project");
    std::fs::rename(&now.work_dir, &away)?;
    link(&away, &now.work_dir)?;
    w.refused("relative", Path::new("./notes/c.txt"), "now leads to").await?;
    ensure!(!away.join("notes/c.txt").exists());
    Ok(())
}

/// Windows writes one folder in many ways, and none of them is another place
#[cfg(windows)]
async fn spellings(w: &World) -> Result<()> {
    let folder = w.inside.join("Long Folder Name");
    std::fs::create_dir_all(&folder)?;
    let text = folder.to_string_lossy().into_owned();
    let cmd = |args: &[&str]| -> Result<String> {
        let out = std::process::Command::new("cmd").arg("/c").args(args).output()?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let short = cmd(&["for", "%I", "in", &format!("(\"{text}\")"), "do", "@echo", "%~sI"]).unwrap_or_default();
    println!("short name: {short}");
    let mut ways = vec![text.to_uppercase(), text.to_lowercase(), text.replace('\\', "/"), format!(r"\\?\{text}")];
    if short.contains('~') {
        ways.push(short);
    }
    cmd(&["subst", "Q:", &w.inside.to_string_lossy()])?;
    if Path::new(r"Q:\").is_dir() {
        ways.push(r"q:\Long Folder Name".into());
    }
    let mut failed = Vec::new();
    for (at, way) in ways.iter().enumerate() {
        let name = format!("way-{at}");
        let both = async {
            w.save(&name, Path::new(way)).await?;
            w.writes(&name, &folder.join(format!("{name}.txt"))).await?;
            w.writes(&name, &Path::new(way).join(format!("{name}-b.txt"))).await
        };
        let result = both.await;
        println!("{way}: {}", if result.is_ok() { "ok" } else { "FAILED" });
        failed.extend(result.err().map(|e| format!("{way}: {e:#}")));
    }
    let _ = cmd(&["subst", "Q:", "/D"]);
    // Not there yet, and then made with other letters
    let new = w.inside.join("newcase");
    w.save("newcase", &new).await?;
    std::fs::create_dir_all(w.inside.join("NewCase"))?;
    w.writes("newcase", &new.join("a.txt")).await?;
    ensure!(failed.is_empty(), "{}", failed.join("\n"));
    Ok(())
}

#[cfg(unix)]
async fn dangling_link(w: &World) -> Result<()> {
    let (file, target) = (w.inside.join("dangling.txt"), w.outside.join("missing.txt"));
    w.save("dangling", &file).await?;
    std::os::unix::fs::symlink(&target, &file)?;
    w.refused("dangling", &file, "symbolic link").await?;
    ensure!(!target.exists());
    Ok(())
}

/// The confirmed path becomes a link to a file outside between the save and the run
#[cfg(unix)]
async fn outside_link(w: &World) -> Result<()> {
    let (file, target) = (w.inside.join("linked.txt"), w.outside.join("private.txt"));
    std::fs::write(&target, "private")?;
    w.save("linked", &file).await?;
    std::os::unix::fs::symlink(&target, &file)?;
    let refused = w.refused("linked", &file, "now leads to").await;
    ensure!(std::fs::read_to_string(&target)? == "private", "the file outside was written");
    refused
}
