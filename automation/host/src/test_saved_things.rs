//! Every kind of saved thing, in each kind of store: files and SQLite always, Postgres and MongoDB when
//! `CLUAIZ_TEST_SAVED_POSTGRES_URL` / `CLUAIZ_TEST_SAVED_MONGODB_URL` name a server. Ids carry a random part, so a
//! database may be used again. The records of users, organisations, projects, notes and chats have tests of their own
//! in `agents/src/memory/test_saved_data.rs`.
use crate::{service, Automation};
use anyhow::{anyhow, ensure, Context, Result};
use cluaiz_agents::memory::backends::{config::StorageConfig, records};
use cluaiz_agents::memory::{activity, agents, directory, notes::NoteStore, store_for, unreadable, NewEvent};
use cluaiz_agents::workspace::projects::Projects;
use cluaiz_api::cep::{extensions, CallCtx};
use cluaiz_cep::{envelope, Principal};
use cluaiz_core::EnvironmentManager;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const STORES: [(&str, &str); 4] = [("files", ""), ("sqlite", ""), ("postgres", "CLUAIZ_TEST_SAVED_POSTGRES_URL"), ("mongodb", "CLUAIZ_TEST_SAVED_MONGODB_URL")];

/// The store this process is for; in the test's own process it runs one process with an empty home for each
fn in_every_store(test: &str) -> Result<Option<String>> {
    if let Ok(store) = std::env::var("CLUAIZ_SAVED_STORE") {
        return Ok(Some(store));
    }
    for (store, variable) in STORES {
        let url = std::env::var(variable).ok();
        if !variable.is_empty() && url.is_none() { continue; }
        let home = std::env::temp_dir().join(format!("cluaiz-things-{}", uuid::Uuid::new_v4().simple()));
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([&format!("test_saved_things::{test}"), "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", &home).env("CLUAIZ_PORT", "8011").env("CLUAIZ_SAVED_STORE", store).env("CLUAIZ_SAVED_URL", url.unwrap_or_default())
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        ensure!(output.status.success() && text.contains("1 passed"), "{store}: {text}{}", String::from_utf8_lossy(&output.stderr));
        let _ = std::fs::remove_dir_all(home);
        eprintln!("{test}: {store} passed");
    }
    Ok(None)
}

fn use_store(store: &str) -> Result<()> {
    if store == "files" { return Ok(()); }
    let memory = EnvironmentManager::current().global_dir.join("memory");
    std::fs::create_dir_all(&memory)?;
    let url = match store {
        "sqlite" => format!("sqlite:{}", memory.join("saved.db").to_string_lossy().replace('\\', "/")),
        _ => std::env::var("CLUAIZ_SAVED_URL")?,
    };
    let kind = if store == "mongodb" { "document" } else { "sql" };
    serde_json::from_value::<StorageConfig>(json!({ "stores": { "db": { "kind": kind, "url": url } }, "default": { "primary": "db" } }))?.save()
}

/// Ann's team, in which Bob is a member, with one of everything
struct Things {
    state: Arc<cluaiz_api::AppState>,
    files: bool,
    ann: String,
    bob: String,
    org: String,
    project: String,
    chat: String,
    note: String,
    artifact: String,
    run: String,
    line: String,
}

/// Those with a record that no other test cuts off
const KINDS: [&str; 4] = ["agent", "automation_settings", "artifact", "activity"];

impl Things {
    async fn call(&self, user: &str, method: &str, params: Value) -> Result<Value> {
        let who = if user == directory::LOCAL_USER { Principal::owner() } else { Principal { id: format!("token:{user}"), user: user.into(), owner: false, ..Principal::owner() } };
        let ctx = CallCtx { state: self.state.clone(), remote: false };
        self.state.cep.invoke(ctx, Arc::new(who), method, params.as_object().cloned().unwrap_or_default(), envelope::Meta::default()).await.map_err(|e| anyhow!("{method}: {e:?}"))
    }

    async fn make(store: &str) -> Result<Self> {
        use_store(store)?;
        ensure!(extensions::install(vec![Arc::new(Automation)]));
        let part: String = uuid::Uuid::new_v4().simple().to_string().chars().take(8).collect();
        let (ann, bob, org) = (format!("u_ann{part}"), format!("u_bob{part}"), format!("org_team{part}"));
        for user in [directory::LOCAL_USER, &ann, &bob] {
            directory::ensure_user(user)?;
        }
        directory::save_org(&directory::Org { id: org.clone(), name: "Team".into(), owner: ann.clone(), members: vec![directory::Member::new(&bob, "member")], ..Default::default() })?;
        let state = Arc::new(cluaiz_api::boot::boot());
        let mut it = Self { state, files: store == "files", ann, bob, org, project: String::new(), chat: String::new(), note: String::new(), artifact: String::new(), run: String::new(), line: format!("act_{part}") };
        let (ann, bob) = (it.ann.clone(), it.bob.clone());
        let text = |value: &Value, name: &str| value[name].as_str().with_context(|| format!("{name}: {value}")).map(str::to_string);

        it.call(&ann, "users.switch", json!({ "org_id": it.org })).await?;
        it.project = text(&it.call(&ann, "projects.create", json!({ "name": "Plan" })).await?, "id")?;
        it.call(&ann, "projects.update", json!({ "id": it.project, "revision": 1, "share": "org" })).await?;
        it.chat = text(&it.call(&ann, "sessions.create", json!({ "title": "Prices", "project_id": it.project, "share": "org" })).await?, "id")?;
        for (user, says) in [(&ann, "The price is 12"), (&bob, "The price is 14")] {
            store_for(&it.chat).append(&it.chat, vec![NewEvent::new("message", json!({ "role": "user", "text": says, "author": { "user": user } }))])?;
        }
        for name in ["raman", "sita"] {
            it.call(&ann, "agents.set", json!({ "session_id": it.chat, "name": name, "instructions": "Answer short." })).await?;
        }
        let note = it.call(&bob, "notes.create", json!({ "text": "Prices are in rupees", "scope": "global" })).await?;
        it.note = text(&note["note"], "id")?;
        for (key, title) in [("m1:0", "Prices"), ("m2:0", "Second")] {
            let saved = it.call(&ann, "artifacts.save", json!({ "session_id": it.chat, "key": key, "title": title, "type": "document", "extension": "md", "text": title })).await?;
            if title == "Prices" { it.artifact = text(&saved["artifact"], "id")?; }
        }
        for name in ["daily", "weekly"] {
            let automation = json!({ "automation": "cluaiz.automation/1", "name": name, "steps": [{ "set": { "value": 2 } }] });
            it.call(&ann, "automations.save", json!({ "project": it.project, "automation": automation, "permissions_confirmed": true })).await?;
        }
        let started = it.call(&bob, "automations.run", json!({ "name": "daily", "project": it.project })).await?;
        it.run = text(&started, "run_id")?;
        it.state.cep.shared().tasks.result(&format!("token:{bob}"), &text(&started["task"], "task_id")?, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
        activity::record(json!({ "id": it.line, "kind": "model_call", "session": it.chat, "model": "m", "input_tokens": 7, "made_by": bob }));
        Ok(it)
    }

    fn agent(&self) -> String { format!("{}/agents/raman", self.chat) }

    /// Kind, owner, organisation, and who made it where that is saved
    fn whose(&self) -> Result<Vec<(&'static str, String, String, Option<String>)>> {
        let session = |id: &str| -> Result<(String, String)> {
            let header = store_for(id).header(id)?.with_context(|| id.to_string())?;
            Ok((directory::owner_of(&header).to_string(), directory::org_of(&header)))
        };
        let name = |value: &Value| value.as_str().map(str::to_string);
        let mut rows = Vec::new();
        let org = directory::org(&self.org)?.context("org")?;
        rows.push(("organisation", org.owner, org.id, None));
        let project = Projects::shared().get(&self.project)?.context("project")?.project;
        rows.push(("project", project.owner().to_string(), project.org(), None));
        let (owner, org) = session(&self.chat)?;
        rows.push(("chat", owner.clone(), org.clone(), None));
        let log = store_for(&self.chat).read(&self.chat)?;
        for says in ["The price is 12", "The price is 14"] {
            let message = log.events.iter().find(|e| e.data.get("text").is_some_and(|text| text == says)).context("message")?;
            rows.push(("message", owner.clone(), org.clone(), name(&message.data["author"]["user"])));
        }
        let (owner, org) = session(&self.agent())?;
        rows.push(("agent", owner, org, None));
        let note = NoteStore::shared().all()?.into_iter().find(|note| note.id == self.note).context("note")?;
        let maker = note.made_by.context("made_by")?;
        rows.push(("note", maker.clone(), directory::personal_org(&maker), Some(maker)));
        let artifact: Value = serde_json::from_str(&self.raw("artifact")?)?;
        rows.push(("artifact", name(&artifact["owner"]).context("owner")?, name(&artifact["org_id"]).context("org_id")?, name(&artifact["versions"][0]["made_by"])));
        let service = service::get(&self.state);
        let scope = service.store_at(&self.project)?.scope_text();
        rows.push(("automation", service.saver(&self.project, "daily")?, session(&crate::runs::automation_session(&scope, "daily"))?.1, None));
        let run = cluaiz_automation::journal::find_run(&service.paths, &self.run)?.context("run")?;
        let (owner, org) = session(&crate::runs::run_session(&run.key()))?;
        assert_eq!(run.owner.as_ref(), Some(&owner));
        rows.push(("run", owner, org, run.made_by));
        let line = self.lines()?.into_iter().find(|line| line["id"] == self.line.as_str()).context("line")?;
        rows.push(("usage line", name(&line["user"]).context("user")?, name(&line["org"]).context("org")?, name(&line["made_by"])));
        Ok(rows)
    }

    fn lines(&self) -> Result<Vec<Value>> {
        let mut lines = activity::day(&chrono::Utc::now().format("%Y-%m-%d").to_string())?;
        lines.retain(|line| line["org"] == self.org.as_str());
        Ok(lines)
    }

    fn file(&self, kind: &str) -> PathBuf {
        let env = EnvironmentManager::current();
        match kind {
            "agent" => env.session_dir(&self.agent()).join("AGENT.md"),
            "artifact" => env.global_dir.join("organisations").join(&self.org).join(".artifact").join(&self.artifact).join("artifact.json"),
            "activity" => {
                let day = chrono::Utc::now().format("%Y-%m-%d").to_string();
                env.global_dir.join("memory/orgs").join(&self.org).join("activity").join(&day[..7]).join(format!("{day}.jsonl"))
            }
            _ => service::get(&self.state).paths.state_dir(&self.project, "daily").join("settings.json"),
        }
    }

    /// Kind and id of a record in a database
    fn record(&self, kind: &str) -> (&'static str, String) {
        match kind {
            "agent" => ("agent", self.agent()),
            "activity" => ("activity", self.line.clone()),
            _ => ("automation_run", format!("{}/daily/settings.json", self.project)),
        }
    }

    fn raw(&self, kind: &str) -> Result<String> {
        if self.files || kind == "artifact" { return Ok(std::fs::read_to_string(self.file(kind))?); }
        let (kind, id) = self.record(kind);
        records::get(kind, &id)?.with_context(|| format!("{kind} {id}"))
    }

    fn put_raw(&self, kind: &str, body: &str) -> Result<()> {
        if self.files || kind == "artifact" { return Ok(std::fs::write(self.file(kind), body)?); }
        let (kind, id) = self.record(kind);
        records::put(kind, &id, &self.org, body)
    }

    /// What Ann's lists show, in the order of `KINDS`
    async fn seen(&self) -> Result<[Vec<String>; 4]> {
        let of = |answer: Value, list: &str, field: &str| -> Vec<String> {
            let mut names: Vec<String> = answer[list].as_array().into_iter().flatten().filter_map(|it| it[field].as_str().map(str::to_string)).collect();
            names.sort();
            names
        };
        Ok([
            of(self.call(&self.ann, "agents.list", json!({ "session_id": self.chat })).await?, "agents", "name"),
            of(self.call(&self.ann, "automations.list", json!({ "project": self.project })).await?, "automations", "name"),
            of(self.call(&self.ann, "artifacts.list", json!({})).await?, "artifacts", "title"),
            self.lines()?.iter().filter_map(|line| line["id"].as_str().map(str::to_string)).collect(),
        ])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_saved_thing_answers_whose_it_is_and_who_made_it() -> Result<()> {
    let Some(store) = in_every_store("every_saved_thing_answers_whose_it_is_and_who_made_it")? else { return Ok(()) };
    let it = Things::make(&store).await?;
    let (ann, bob, team) = (it.ann.as_str(), it.bob.as_str(), it.org.as_str());
    let bobs = directory::personal_org(bob);
    let table = [
        ("organisation", ann, team, None),
        ("project", ann, team, None),
        ("chat", ann, team, None),
        ("message", ann, team, Some(ann)),
        ("message", ann, team, Some(bob)),
        ("agent", ann, team, None),
        ("note", bob, bobs.as_str(), Some(bob)),
        ("artifact", ann, team, Some(ann)),
        ("automation", ann, team, None),
        ("run", ann, team, Some(bob)),
        ("usage line", ann, team, Some(bob)),
    ];
    let expected: Vec<_> = table.iter().map(|(kind, owner, org, maker)| (*kind, owner.to_string(), org.to_string(), maker.map(str::to_string))).collect();
    assert_eq!(it.whose()?, expected, "{store}");

    // As a later version may have written them: with fields that this one does not know
    for kind in KINDS {
        let body = it.raw(kind)?;
        let more = if kind == "agent" {
            body.replacen("---\n", "---\nx_team: t1\n", 1)
        } else {
            let one = body.lines().find(|line| kind != "activity" || line.contains(&it.line)).context("line")?;
            let mut record: Value = serde_json::from_str(if kind == "activity" { one } else { &body })?;
            record["x_team"] = json!({ "id": "t1" });
            if kind == "activity" { body.replace(one, &record.to_string()) } else { record.to_string() }
        };
        it.put_raw(kind, &more)?;
    }
    let seen = it.seen().await?;
    assert_eq!(it.whose()?, expected, "{store}: with unknown fields");
    it.call(ann, "artifacts.update", json!({ "id": it.artifact, "title": "Prices 2027" })).await?;
    assert!(it.raw("artifact")?.contains("x_team"), "{store}: kept when it is changed");
    assert_eq!((seen[0].len(), seen[1].len(), seen[2].len()), (2, 2, 2), "{store}: {seen:?}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thing_that_cannot_be_read_is_named_and_the_others_stay() -> Result<()> {
    let Some(store) = in_every_store("a_thing_that_cannot_be_read_is_named_and_the_others_stay")? else { return Ok(()) };
    let it = Things::make(&store).await?;
    let (whose, seen) = (it.whose()?, it.seen().await?);
    let named = |it: &Things, kind: &str| {
        let id = match kind {
            "agent" => it.agent(),
            "artifact" => it.artifact.clone(),
            "activity" if it.files => it.file(kind).file_name().unwrap().to_string_lossy().to_string(),
            "activity" => it.line.clone(),
            _ => format!("{}/daily", it.project),
        };
        unreadable::Unreadable { kind: kind.into(), id }
    };
    for cut in [true, false] {
        for kind in KINDS {
            let whole = it.raw(kind)?;
            let body = match (cut, kind) {
                // A day's file: only its last line is cut off
                (true, "activity") if it.files => whole[..whole.trim_end().len() - 20].to_string(),
                (false, "activity") if it.files => continue,
                (true, _) => whole[..whole.len() / 2].to_string(),
                (false, _) => String::new(),
            };
            it.put_raw(kind, &body)?;
            let left = it.seen().await.with_context(|| format!("{store}: {kind}"))?;
            // Only that one is gone, and from its own list; an automation is still listed, with what is wrong
            for (n, of) in KINDS.iter().enumerate() {
                let missing = usize::from(*of == kind && kind != "automation_settings");
                assert_eq!(left[n].len() + missing, seen[n].len(), "{store}: {of} with a damaged {kind}: {left:?} of {seen:?}");
                assert!(left[n].iter().all(|it| seen[n].contains(it)));
            }
            assert_eq!(it.raw(kind)?, body, "{store}: {kind} was written over");
            let record = serde_json::to_value(named(&it, kind))?;
            let told = it.call(directory::LOCAL_USER, "system.info", json!({})).await?["unreadable_records"].clone();
            assert!(told.as_array().is_some_and(|all| all.contains(&record)), "{store}: {record} in {told}");
            assert!(it.call(&it.ann, "system.info", json!({})).await?.get("unreadable_records").is_none(), "{store}: only for the machine's own user");
            it.put_raw(kind, &whole)?;
            assert_eq!(it.seen().await?, seen, "{store}: {kind} is back");
            assert!(!unreadable::list().contains(&named(&it, kind)), "{store}: {kind} is named no longer");
        }
        assert_eq!(it.whose()?, whose, "{store}");
    }
    Ok(())
}

/// An Engine is killed while it changes an agent and an automation's settings and adds usage lines: the two are whole,
/// and no line that was there is lost. Notes, projects, chats, users, organisations and artifacts have such a test each
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_in_the_middle_of_a_write_leaves_them_whole() -> Result<()> {
    const TEST: &str = "a_stop_in_the_middle_of_a_write_leaves_them_whole";
    const WRITER: &str = "CLUAIZ_THINGS_WRITER";
    if let Ok(ids) = std::env::var(WRITER) {
        let ids: Value = serde_json::from_str(&ids)?;
        let id = |name: &str| ids[name].as_str().unwrap_or_default().to_string();
        ensure!(extensions::install(vec![Arc::new(Automation)]));
        let service = service::get(&Arc::new(cluaiz_api::boot::boot()));
        let store = service.store_at(&id("project"))?;
        for n in 0u64.. {
            let text = format!("{n}{}", "x".repeat(20_000));
            let def = agents::AgentDef { name: "raman".into(), instructions: text.clone(), ..Default::default() };
            agents::save(&id("chat"), "raman", &def)?;
            store.set_settings("daily", &json!({ "enabled": true, "made_by": id("ann"), "permissions": { "x": text } }))?;
            activity::record(json!({ "kind": "model_call", "session": id("chat"), "model": "m", "input_tokens": 1 }));
        }
    }
    let Some(store) = in_every_store(TEST)? else { return Ok(()) };
    let it = Things::make(&store).await?;
    let ids = json!({ "project": it.project, "chat": it.chat, "ann": it.ann });
    let mut before = it.lines()?.len();
    let written = || agents::get(&it.chat, "raman").ok().flatten().map(|agent| agent.instructions);
    let told = std::env::temp_dir().join(format!("cluaiz-things-writer-{}.txt", std::process::id()));
    for wait in [300u64, 530, 710] {
        let earlier = written();
        let mut writer = std::process::Command::new(std::env::current_exe()?).args([&format!("test_saved_things::{TEST}"), "--exact"])
            .env(WRITER, ids.to_string()).stdout(std::fs::File::create(&told)?).stderr(std::process::Stdio::null()).spawn()?;
        // From its first write on: a slow machine needs seconds to start the program
        for _ in 0..600 {
            if written() != earlier && it.lines()?.len() > before { break }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        assert!(writer.try_wait()?.is_none(), "{store}: the writer ended by itself: {}", std::fs::read_to_string(&told).unwrap_or_default());
        writer.kill()?;
        writer.wait()?;
        let agent = agents::get(&it.chat, "raman")?.context("agent")?;
        assert!(agent.instructions.trim_start_matches(|c: char| c.is_ascii_digit()).len() == 20_000, "{store}: a whole agent");
        let settings = service::get(&it.state).store_at(&it.project)?.settings("daily")?;
        assert_eq!((&settings["enabled"], settings["made_by"].as_str()), (&json!(true), Some(it.ann.as_str())), "{store}");
        // The next line is not lost to one that was cut off
        activity::record(json!({ "id": format!("act_{wait}_{}", it.project), "kind": "model_call", "session": it.chat, "model": "m" }));
        let lines = it.lines()?;
        assert!(lines.iter().any(|line| line["id"] == format!("act_{wait}_{}", it.project).as_str()), "{store}");
        assert!(lines.len() > before + 1, "{store}: it did write: {} after {before}", lines.len());
        before = lines.len();
    }
    let _ = std::fs::remove_file(&told);
    assert_eq!(it.seen().await?[..2], [vec!["raman".to_string(), "sita".into()], vec!["daily".into(), "weekly".into()]], "{store}");
    Ok(())
}
