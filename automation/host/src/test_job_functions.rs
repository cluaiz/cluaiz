//! The functions of a background job (`cluaiz_api::cep::methods::voice::making`) against the real
//! `automations.*` and `agents.*` methods, and once through the chat with its approval card. Only the
//! model is a stand-in: a small HTTP provider that gives prepared answers.
use crate::Automation;
use anyhow::{anyhow, ensure, Context, Result};
use axum::{extract::State, response::IntoResponse, routing::post, Json, Router};
use cluaiz_agents::{
    memory::{directory, store_for},
    workspace::projects::Projects,
};
use cluaiz_api::{
    cep::{extensions, extensions::Extension, methods::voice::making, CallCtx},
    handlers::chat::{chat_completions, ExternalChatRequest},
    voice::session::Owner,
    AppState,
};
use cluaiz_cep::{envelope, Call, CepError, Meta, Principal, Registry, Scope};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

const MODEL: &str = "mock/writer";
const OK: &str = r#"{"automation":"cluaiz.automation/1","name":"greet","description":"Says hello","steps":[{"id":"a","set":{"greeting":"hi"}}]}"#;
const BROKEN: &str = r#"{"automation":"cluaiz.automation/1","name":"greet","steps":[{"id":"a","sett":{"greeting":"hi"}}]}"#;

/// Gives a test the `Call` of a person, as `work.start` has it
struct Door;
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Ask {
    chat: String,
    project: Option<String>,
    /// Another model than the stand-in
    model: Option<String>,
    /// The calls of one job, in order: the function and its arguments, where `$draft` is the last draft's id
    #[serde(default)]
    calls: Vec<(String, Value)>,
    /// The body of a chat request that gets the functions
    body: Option<Value>,
}
impl Extension for Door {
    fn register(&self, registry: &mut Registry<CallCtx>) {
        let meta = Meta::new(Scope::Read, "Test").example(json!({"chat":"c"}), json!(1));
        registry.add("jobtest.run", meta, |ctx: CallCtx, call: Call, p: Ask| async move {
            let header = store_for(&p.chat).header(&p.chat).ok().flatten().unwrap_or_default();
            let owner = Owner {
                principal: call.principal.id.clone(),
                organization: directory::org_of(&header),
                project: p.project,
                chat: p.chat,
            };
            let (tools, made) = making::functions(&ctx, &call, &owner, p.model.as_deref().unwrap_or(MODEL)).await;
            let end = || match made.end(Ok("My text.".into())) {
                Ok(text) => json!(text),
                Err(e) => json!({"failed":e.kind()}),
            };
            if let Some(body) = p.body {
                let mut request: ExternalChatRequest =
                    serde_json::from_value(body).map_err(|e| CepError::internal(&e.to_string()))?;
                request.turn_tools = Some(Arc::new(tools));
                let response = chat_completions(State(ctx.state.clone()), Json(request)).await;
                let bytes = axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap_or_default();
                return Ok(json!({"stream":String::from_utf8_lossy(&bytes),"end":end()}));
            }
            let mut answers: Vec<Value> = Vec::new();
            for (function, arguments) in p.calls {
                let arguments = with_draft(arguments, &json!(answers).to_string());
                let answer = (tools.run)(function, arguments).await;
                answers.push(serde_json::from_str(&answer).map_err(|_| CepError::internal(&answer))?);
            }
            Ok(json!({"schemas":tools.schemas,"answers":answers,"end":end()}))
        });
    }
}

/// The arguments with the last draft id that stands in `said`
fn with_draft(arguments: Value, said: &str) -> Value {
    let said = said.replace('\\', "");
    let ids = said.split("\"draft\":\"").skip(1).filter_map(|rest| rest.get(..6));
    match ids.last() {
        Some(id) => serde_json::from_str(&arguments.to_string().replace("$draft", id)).unwrap(),
        None => arguments,
    }
}

/// The stand-in provider: prepared answers in order, and the requests it got
#[derive(Default)]
struct Provider {
    answers: Mutex<VecDeque<Value>>,
    asked: Mutex<Vec<Value>>,
}
async fn answer(State(p): State<Arc<Provider>>, Json(request): Json<Value>) -> impl IntoResponse {
    let said = request["messages"].to_string();
    p.asked.lock().unwrap().push(request);
    let next = p.answers.lock().unwrap().pop_front();
    let Some(next) = next else {
        std::future::pending::<()>().await;
        unreachable!()
    };
    let (delta, why) = match next {
        Value::String(text) => (json!({"role":"assistant","content":text}), "stop"),
        call => {
            let function = json!({"name":call["name"],"arguments":with_draft(call["arguments"].clone(), &said).to_string()});
            let calls = json!([{"index":0,"id":"c1","type":"function","function":function}]);
            (json!({"role":"assistant","tool_calls":calls}), "tool_calls")
        }
    };
    let chunk = |delta: Value, why: Value| {
        let choices = json!([{"index":0,"delta":delta,"finish_reason":why}]);
        format!("data: {}\n\n", json!({"id":"m","object":"chat.completion.chunk","choices":choices}))
    };
    let body = format!("{}{}data: [DONE]\n\n", chunk(delta, Value::Null), chunk(json!({}), json!(why)));
    ([("content-type", "text/event-stream")], body)
}

struct Chat {
    id: String,
    project: Option<String>,
}
struct World {
    state: Arc<AppState>,
    provider: Arc<Provider>,
}
impl World {
    async fn invoke(&self, who: &Arc<Principal>, method: &str, params: Value) -> Result<Value, CepError> {
        let Value::Object(params) = params else { unreachable!() };
        let meta = envelope::Meta { stop_with_caller: true, ..Default::default() };
        self.state.cep.invoke(CallCtx { state: self.state.clone(), remote: false }, who.clone(), method, params, meta).await
    }
    /// `invoke` for a call that must work
    async fn get(&self, who: &Arc<Principal>, method: &str, params: Value) -> Result<Value> {
        self.invoke(who, method, params).await.map_err(|e| anyhow!("{method}: {e:?}"))
    }
    async fn run(&self, who: &Arc<Principal>, chat: &Chat, function: &str, arguments: Value) -> Result<Value> {
        Ok(self.job(who, chat, json!([[function, arguments]])).await?["answers"][0].clone())
    }
    /// One job with its calls in order: `answers` and its `end`
    async fn job(&self, who: &Arc<Principal>, chat: &Chat, calls: Value) -> Result<Value> {
        self.get(who, "jobtest.run", json!({"chat":chat.id,"project":chat.project,"calls":calls})).await
    }
    /// A draft of `flow` and the save of it: the answer of the save, or of the draft that was not valid
    async fn save(&self, who: &Arc<Principal>, chat: &Chat, flow: Value) -> Result<Value> {
        let done = self.job(who, chat, json!([["draft_automation", {"flow":flow}], ["save_automation", {"draft":"$draft"}]])).await?;
        let draft = &done["answers"][0];
        Ok(if draft["valid"] == true { done["answers"][1].clone() } else { draft.clone() })
    }
    fn prepare(&self, answers: Vec<Value>) {
        *self.provider.answers.lock().unwrap() = answers.into();
        self.provider.asked.lock().unwrap().clear();
    }
    fn asked(&self) -> Vec<Value> {
        self.provider.asked.lock().unwrap().clone()
    }
    async fn chat(&self, who: &Arc<Principal>, project: Option<&str>) -> Result<Chat> {
        let made = self.get(who, "sessions.create", json!({"title":"t","project_id":project})).await?;
        Ok(Chat { id: made["id"].as_str().context("id")?.into(), project: project.map(String::from) })
    }
    /// The one approval that is open, as the user sees it
    async fn pending(&self) -> Result<cluaiz_cep::approval::Approval> {
        // A machine under load needs its time to come to the question
        for _ in 0..1200 {
            if let Some(one) = self.state.cep.shared().approvals.pending().pop() {
                return Ok(one);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(anyhow!("nothing asks for an approval"))
    }
    fn decide(&self, id: &str, yes: bool, why: Option<&str>) -> Result<()> {
        let decided = self.state.cep.shared().approvals.decide(id, yes, why.map(String::from));
        decided.map(|_| ()).map_err(|e| anyhow!("{e:?}"))
    }
    fn nothing_asks(&self) -> Result<()> {
        let open = self.state.cep.shared().approvals.pending();
        ensure!(open.is_empty(), "{open:?}");
        Ok(())
    }
    async fn saved(&self, who: &Arc<Principal>, chat: &Chat) -> Result<Vec<String>> {
        let list = self.get(who, "automations.list", json!({"project":chat.project})).await?;
        let list = list["automations"].as_array().into_iter().flatten();
        Ok(list.filter_map(|a| a["name"].as_str().map(String::from)).collect())
    }
    /// The stream of a chat turn with the functions, and the end of its job
    async fn talk(&self, who: &Arc<Principal>, chat: &Chat, mode: &str) -> Result<(String, Value)> {
        let messages = json!([{"role":"user","content":"save it"}]);
        let body = json!({"model":MODEL,"stream":true,"session_id":chat.id,"approval_mode":mode,"messages":messages});
        let done = self.get(who, "jobtest.run", json!({"chat":chat.id,"project":chat.project,"body":body})).await?;
        Ok((done["stream"].as_str().unwrap_or_default().to_owned(), done["end"].clone()))
    }
}
fn key(name: &str, scopes: &[Scope], groups: Option<&[&str]>) -> Arc<Principal> {
    let groups = groups.map(|g| g.iter().map(|g| g.to_string()).collect());
    Arc::new(Principal { id: format!("token:{name}"), user: format!("u_token_{name}"), scopes: scopes.to_vec(), owner: false, groups, ..Principal::owner() })
}
fn flow(name: &str) -> String {
    OK.replace("\"greet\"", &format!("\"{name}\""))
}
fn says(answer: &Value, words: &str) -> bool {
    answer["done"] == false && answer["error"].as_str().is_some_and(|e| e.contains(words))
}

const ALL: [Scope; 3] = [Scope::Read, Scope::Write, Scope::Exec];
const NAME: &str = "test_job_functions::a_job_drafts_saves_and_makes_agents_with_the_rights_of_its_user";

#[tokio::test(flavor = "multi_thread")]
async fn a_job_drafts_saves_and_makes_agents_with_the_rights_of_its_user() -> Result<()> {
    let Some(root) = std::env::var_os("CLUAIZ_JOBTEST_ROOT").map(std::path::PathBuf::from) else {
        // A process of its own: the home and the installed extensions are the same for a whole process
        let root = std::env::temp_dir().join(format!("jobtest-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("home/config"))?;
        // The folder for temporary files is a link on macOS, and a place behind a link is asked about
        #[cfg(unix)]
        let root = root.canonicalize()?;
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([NAME, "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", root.join("home"))
            .env("CLUAIZ_PORT", "8011")
            .env("CLUAIZ_JOBTEST_ROOT", &root)
            .output()?;
        let _ = std::fs::remove_dir_all(&root);
        let out = String::from_utf8_lossy(&output.stdout);
        println!("{out}");
        ensure!(output.status.success() && out.contains("1 passed"), "{}", String::from_utf8_lossy(&output.stderr));
        return Ok(());
    };
    let provider = Arc::new(Provider::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let router = Router::new().route("/v1/chat/completions", post(answer)).with_state(provider.clone());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let config = root.join("home/config");
    let mock = json!({"type":"openai","base_url":format!("http://{address}/v1"),"api_key":"test","models":{"writer":{}}});
    std::fs::write(config.join("providers.json"), json!({"providers":{"mock":mock}}).to_string())?;
    // Each chat below is as strict as it says; the Engine itself allows all
    std::fs::write(config.join("permission.json"), json!({"agent_security_mode":"full_access"}).to_string())?;

    ensure!(extensions::install(vec![Arc::new(Automation), Arc::new(Door)]));
    directory::ensure_user(directory::LOCAL_USER)?;
    let w = World { state: Arc::new(cluaiz_api::boot::boot()), provider };
    let owner = Arc::new(Principal::owner());
    let project = Projects::shared().create("u_owner", "work", None)?;
    let id = project.project.id.clone();
    // The keys below may use this project: it is opened to its organisation, and they are in it
    let mut personal = directory::org(&project.project.org())?.context("organisation of the project")?;
    personal.members.extend(["a", "b", "c", "bot"].map(|key| directory::Member::new(&format!("u_token_{key}"), "member")));
    directory::save_org(&personal)?;
    Projects::shared().change(&project.project.id, project.project.revision, cluaiz_agents::workspace::projects::Change { share: Some("org".into()), ..Default::default() })?;
    let chat = w.chat(&owner, Some(&id)).await?;

    rights(&w, &owner, &chat).await.context("rights")?;
    println!("ok rights");
    drafts(&w, &owner, &chat).await.context("drafts")?;
    println!("ok drafts");
    corrects(&w, &owner, &chat).await.context("corrects")?;
    println!("ok corrects");
    saves(&w, &owner, &chat, &project.work_dir).await.context("saves")?;
    println!("ok saves");
    another_caller(&w, &id).await.context("another caller")?;
    println!("ok another caller");
    wrong_project(&w, &owner, &chat).await.context("wrong project")?;
    println!("ok wrong project");
    agents(&w, &owner, &chat).await.context("agents")?;
    println!("ok agents");
    through_the_chat(&w, &owner, &chat).await.context("through the chat")?;
    println!("ok through the chat");
    Ok(())
}

async fn rights(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    let no_automations: Option<&[&str]> = Some(&["jobtest", "chat", "sessions", "agents"]);
    let offered = [
        (owner.clone(), json!(["draft_automation", "save_automation", "create_agent"])),
        (key("a", &ALL, no_automations), json!(["create_agent"])),
        (key("b", &[Scope::Read], None), json!([])),
    ];
    for (who, expected) in offered {
        let done = w.get(&who, "jobtest.run", json!({"chat":chat.id})).await?;
        ensure!(done["end"] == "My text.", "a job that makes nothing by choice ends as it says: {done}");
        let names: Value = done["schemas"].as_array().into_iter().flatten().map(|s| s["function"]["name"].clone()).collect();
        ensure!(names == expected, "{}: {names}", who.id);
    }
    // A model that calls a function it was not offered gets no further than the method's own check
    let who = key("c", &ALL, no_automations);
    let own = w.chat(&who, None).await?;
    for (function, given) in [("draft_automation", json!({"flow":OK})), ("save_automation", json!({"draft":"a1b2c3"}))] {
        let refused = w.run(&who, &own, function, given).await?;
        ensure!(refused["done"] == false && refused["error"].is_string(), "{refused}");
    }
    // The chat of somebody else
    let agent = json!({"name":"x","description":"d","instructions":"i"});
    let refused = w.run(&who, chat, "create_agent", agent).await?;
    ensure!(refused["done"] == false, "{refused}");
    ensure!(w.saved(owner, chat).await?.is_empty());
    w.nothing_asks()
}

async fn drafts(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    // The writer corrects itself
    w.prepare(vec![json!(BROKEN), json!(OK), json!("{}")]);
    let draft = w.run(owner, chat, "draft_automation", json!({"request":"Say hello"})).await?;
    ensure!(draft["valid"] == true && draft["saved"] == false, "{draft}");
    ensure!(draft["flow"].as_str().is_some_and(|f| f.contains("name: greet")), "{draft}");
    let asked = w.asked();
    ensure!(asked.iter().all(|r| r["model"] == "writer"), "the job's own model writes");
    ensure!(asked[1].to_string().contains("sett"), "the problem went back to the writer: {}", asked[1]);

    // It cannot: the job gets the places, the text and the guide, and repairs it itself
    w.prepare(vec![json!(BROKEN); 4]);
    let failed = w.run(owner, chat, "draft_automation", json!({"request":"Say hello"})).await?;
    ensure!(failed["done"] == false && failed["valid"] == false, "{failed}");
    let problems = failed["problems"].as_array().context("problems")?;
    let first = |p: &Value| p["path"].as_str().is_some_and(|p| p.starts_with("/steps/0")) && p["problem"].is_string();
    ensure!(problems.iter().any(first), "{failed}");
    println!("problems: {}", failed["problems"]);
    let text = failed["flow"].as_str().context("flow")?;
    let guide = failed["guide"].as_str().context("guide")?;
    ensure!(guide.contains("# Step kinds") && guide.contains("`fs.write`"));
    println!("guide: {} characters", guide.chars().count());
    let checked = w.run(owner, chat, "draft_automation", json!({"flow":text.replace("sett:", "set:")})).await?;
    ensure!(checked["valid"] == true && checked["permissions"] == json!({}), "{checked}");
    // A text that cannot be read names its line
    let unread = json!({"flow":"automation: cluaiz.automation/1\nname: [greet\nsteps: x"});
    let unread = w.run(owner, chat, "draft_automation", unread).await?;
    ensure!(unread["problems"][0]["line"].is_number(), "{unread}");
    let nothing = w.run(owner, chat, "draft_automation", json!({})).await?;
    ensure!(nothing["done"] == false, "{nothing}");

    // A stopped job stops its draft: the provider never answers here
    w.prepare(Vec::new());
    let waits = w.run(owner, chat, "draft_automation", json!({"request":"Say hello"}));
    ensure!(tokio::time::timeout(Duration::from_secs(2), waits).await.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let tasks = w.state.cep.shared().tasks.list("owner");
    let drafts: Vec<_> = tasks.iter().filter(|t| t["method"] == "automations.draft").collect();
    ensure!(!drafts.is_empty() && drafts.iter().all(|t| t["status"] != "working"), "{tasks:?}");
    ensure!(w.saved(owner, chat).await?.is_empty(), "a draft saves nothing");
    Ok(())
}

/// What a model gets that writes the automation itself, how often it corrects, and how such a job ends
async fn corrects(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    // An installed model gets the form of an automation with the function, and the guide on its first call
    let calls = json!([["draft_automation", {"request":"Say hello"}]]);
    let params = json!({"chat":chat.id,"project":chat.project,"model":"installed-writer","calls":calls});
    let job = w.get(owner, "jobtest.run", params).await?;
    let form = &job["schemas"][0]["function"]["parameters"]["properties"]["flow"];
    let step = &form["properties"]["steps"]["items"]["properties"];
    ensure!(step["call"]["type"] == "string", "{form}");
    // A grammar writes the keys in this order: a step begins with its id and its kind, then its input
    let keys: Vec<_> = step.as_object().context("step")?.keys().map(String::as_str).collect();
    ensure!(keys.starts_with(&["id", "when"]) && keys.ends_with(&["with"]), "{keys:?}");
    ensure!(job["answers"][0]["guide"].as_str().is_some_and(|g| g.contains("# Step kinds")), "{job}");
    ensure!(job["end"]["failed"] == "nothing_made", "it began and wrote nothing: {}", job["end"]);

    // Text inside text without its escapes: the answer shows the place
    let text = r#"{"automation":"cluaiz.automation/1","name":"greet","steps":[{"id":"a","set":{"greeting":"say "hi" now"}}]}"#;
    let unread = w.run(owner, chat, "draft_automation", json!({"flow":text})).await?;
    ensure!(unread["problems"][0]["near"].as_str().is_some_and(|n| n.contains("say \"")), "{unread}");
    ensure!(unread["next"].as_str().is_some_and(|n| n.contains("as the object `flow`")), "{unread}");
    println!("unread: {} ... example {}", unread["problems"], unread["example"]);
    // The same as an object is read, with every character
    let mut whole: Value = serde_json::from_str(OK)?;
    whole["steps"][0]["set"]["greeting"] = json!("say \"hi\" now: {{1}}\n# no comment");
    let read = w.run(owner, chat, "draft_automation", json!({"flow":whole})).await?;
    ensure!(read["valid"] == true && read["draft"].as_str().is_some_and(|d| d.len() == 6), "{read}");

    // The same problem again and again
    let broken: Value = serde_json::from_str(BROKEN)?;
    let call = json!(["draft_automation", {"flow":broken}]);
    let job = w.job(owner, chat, json!([call, call, call])).await?;
    let next = |i: usize| job["answers"][i]["next"].as_str().unwrap_or_default().to_owned();
    ensure!(next(0).contains("only these places") && next(1).contains("same problem as before") && next(2).contains("Stop here"), "{job}");
    let first = &job["answers"][0]["problems"][0];
    ensure!(first["path"].as_str().is_some_and(|p| p.starts_with("/steps/0")) && first.get("line").is_none(), "{first}");
    ensure!(job["answers"][0]["example"]["steps"].is_array(), "{job}");
    ensure!(job["end"]["failed"] == "nothing_made", "{}", job["end"]);
    let named = json!({"flow":flow("Good Morning")});
    let named = w.run(owner, chat, "draft_automation", named).await?;
    ensure!(named["problems"][0]["path"] == "/name" && named["example"]["name"].is_string(), "{named}");

    // Only the last draft of the same job is saved
    let (a, b) = (json!(["draft_automation", {"flow":flow("one")}]), json!(["draft_automation", {"flow":flow("two")}]));
    let job = w.job(owner, chat, json!([a])).await?;
    let old = job["answers"][0]["draft"].clone();
    ensure!(job["end"].as_str().is_some_and(|e| e.starts_with("My text.") && e.contains("\"one\" was written but not saved")), "{job}");
    let job = w.job(owner, chat, json!([b, ["save_automation", {"draft":old}]])).await?;
    ensure!(says(&job["answers"][1], "not the last draft") && job["answers"][1]["last_draft"]["name"] == "two", "{job}");
    ensure!(says(&w.run(owner, chat, "save_automation", json!({"draft":old})).await?, "no draft of this id"));
    ensure!(w.saved(owner, chat).await?.is_empty());
    w.nothing_asks()
}

async fn saves(w: &World, owner: &Arc<Principal>, chat: &Chat, folder: &std::path::Path) -> Result<()> {
    let target = folder.join("out.txt").display().to_string().replace('\\', "/");
    let steps = json!([{"call":"fs.write","with":{"path":target,"text":"hello"}}]);
    let text = json!({"automation":"cluaiz.automation/1","name":"note","on":[{"schedule":"0 9 * * *"}],"steps":steps});
    let job = w.job(owner, chat, json!([["draft_automation", {"flow":text}], ["save_automation", {"draft":"$draft"}]])).await?;
    ensure!(job["answers"][0]["permissions"]["methods"] == json!(["fs.write"]), "{job}");
    ensure!(job["end"] == "My text.", "{job}");
    let saved = &job["answers"][1];
    println!("saved: {saved}");
    ensure!(saved["saved"] == true && saved["enabled"] == false && saved["name"] == "note", "{saved}");
    ensure!(saved["triggers"].as_str().is_some_and(|t| t.starts_with("Off (schedule)")), "{saved}");
    ensure!(saved["how_to_run"].as_str().is_some_and(|t| t.contains("cluaiz automation run note")), "{saved}");
    let read = || w.get(owner, "automations.get", json!({"name":"note","project":chat.project}));
    let kept = read().await?;
    ensure!(kept["automation"]["enabled"] == false, "{kept}");

    // The name exists: it is refused and the file stays
    let refused = w.save(owner, chat, json!(text.to_string().replace("hello", "changed"))).await?;
    ensure!(says(&refused, "of this name"), "{refused}");
    ensure!(read().await?["text"] == kept["text"], "the file was changed");

    // It is in the project of the chat, not in the current folder, and runs by hand
    let elsewhere = w.saved(owner, &Chat { id: chat.id.clone(), project: None }).await?;
    ensure!(!elsewhere.contains(&"note".to_owned()), "{elsewhere:?}");
    ensure!(!std::path::Path::new(&target).exists(), "it has not run");
    let started = w.get(owner, "automations.run", json!({"name":"note","project":chat.project})).await?;
    let task = started["task"]["task_id"].as_str().context("task")?;
    let done = w.state.cep.shared().tasks.result("owner", task, 20_000).await.map_err(|e| anyhow!("{e:?}"))?;
    ensure!(std::fs::read_to_string(&target).ok().as_deref() == Some("hello"), "{done}");
    println!("run by hand: {}", done["status"]);
    #[cfg(unix)]
    places(w, owner, chat, folder, &needed_for(&target)).await?;
    w.nothing_asks()
}
fn needed_for(target: &str) -> Value {
    json!({"methods":["fs.write"],"folders":[target],"scopes":["write"]})
}
/// Where a confirmed folder leads is kept at the user's yes. A job cannot give, change or renew it
#[cfg(unix)]
async fn places(w: &World, owner: &Arc<Principal>, chat: &Chat, folder: &std::path::Path, needed: &Value) -> Result<()> {
    let store = crate::service::get(&w.state).store_at(chat.project.as_deref().context("project")?)?;
    let kept = store.settings("note")?;
    ensure!(kept["permissions"]["folders_resolved"].is_object(), "{kept}");
    let target = needed["folders"][0].as_str().context("target")?;
    let private = folder.join("private.txt");
    std::fs::write(&private, "private")?;
    std::fs::remove_file(target)?;
    std::os::unix::fs::symlink(&private, target)?;
    let text = |name: &str, path: &str| {
        let steps = json!([{"call":"fs.write","with":{"path":path,"text":"hello"}}]);
        json!({"automation":"cluaiz.automation/1","name":name,"steps":steps})
    };
    let save = |flow: Value| w.save(owner, chat, flow);
    // The same name again
    ensure!(says(&save(text("note", target)).await?, "of this name"));
    // Places given as permissions, or written in the text
    let mut own = needed.clone();
    own["folders_resolved"] = json!({target:private});
    let given = json!([["draft_automation", {"flow":text("own", target)}], ["save_automation", {"draft":"$draft","permissions":own}]]);
    ensure!(says(&w.job(owner, chat, given).await?["answers"][1], "permissions"));
    let mut written = text("own", target);
    written["permissions"] = own;
    ensure!(save(written).await?["problems"].is_array());
    // A new automation for the link: the job is told where it leads and nothing is confirmed
    let linked = save(text("own", target)).await?;
    ensure!(linked["done"] == false && linked["links"][target].as_str().is_some_and(|p| p.ends_with("private.txt")), "{linked}");
    println!("a link in a new automation: {}", linked["error"]);
    ensure!(!w.saved(owner, chat).await?.contains(&"own".to_owned()));
    ensure!(store.settings("note")? == kept, "a job changed what was confirmed");
    let run = w.invoke(owner, "automations.run", json!({"name":"note","project":chat.project})).await;
    ensure!(run.err().is_some_and(|e| e.message.contains("now leads to")));
    ensure!(std::fs::read_to_string(&private)? == "private");
    Ok(())
}

/// A caller who is not the user of this machine needs that user's approval, in every mode of the chat
async fn another_caller(w: &World, project: &str) -> Result<()> {
    let who = key("bot", &ALL, None);
    let chat = w.chat(&who, Some(project)).await?;
    let mut events = cluaiz_cep::events::subscribe();
    let steps = json!([{"id":"m","call":"models.list"}]);
    let text = json!({"automation":"cluaiz.automation/1","name":"by-bot","steps":steps});
    let save = || w.save(&who, &chat, text.clone());
    let answered = |yes: bool| async move {
        let asked = w.pending().await?;
        ensure!(asked.method == "automations.save" && asked.principal == "token:bot", "{asked:?}");
        ensure!(asked.target.contains("models.list") && asked.target.contains("by-bot"), "not the whole text: {asked:?}");
        w.decide(&asked.id, yes, (!yes).then_some("not now"))
    };
    let (refused, _) = tokio::try_join!(save(), answered(false))?;
    ensure!(says(&refused, "not now"), "{refused}");
    // The user was asked once, with the whole text: not first with a short question that goes away again
    let mut asked = 0;
    while let Ok(event) = events.try_recv() {
        asked += usize::from(event.name == "approval.requested");
    }
    ensure!(asked == 1, "asked {asked} times");
    // The job is stopped while it waits: the question is taken back
    ensure!(tokio::time::timeout(Duration::from_secs(2), save()).await.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.nothing_asks()?;
    // Nobody answers
    let started = std::time::Instant::now();
    let silent = save().await?;
    ensure!(says(&silent, "nobody answered"), "{silent}");
    println!("nobody answered: given up after {} s", started.elapsed().as_secs());
    w.nothing_asks()?;
    ensure!(!w.saved(&who, &chat).await?.contains(&"by-bot".to_owned()));
    let (saved, _) = tokio::try_join!(save(), answered(true))?;
    ensure!(saved["saved"] == true && saved["enabled"] == false, "{saved}");
    ensure!(w.saved(&who, &chat).await?.contains(&"by-bot".to_owned()));
    w.nothing_asks()
}

async fn wrong_project(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    let other = Projects::shared().create("u_owner", "other", None)?.project.id;
    let wrong = Chat { id: chat.id.clone(), project: Some(other.clone()) };
    let refused = w.save(owner, &wrong, json!(flow("moved"))).await?;
    ensure!(refused["done"] == false, "{refused}");
    let named = w.run(owner, chat, "draft_automation", json!({"flow":flow("moved"),"project":other})).await?;
    ensure!(says(&named, "project"), "{named}");
    ensure!(w.saved(owner, &wrong).await?.is_empty());
    ensure!(!w.saved(owner, chat).await?.contains(&"moved".to_owned()));
    Ok(())
}

async fn agents(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    let raman = |text: &str| json!({"name":"raman","description":"Reads reports","instructions":text});
    let made = w.run(owner, chat, "create_agent", raman("You read reports.")).await?;
    ensure!(made["created"] == true && made["name"] == "raman", "{made}");
    let again = w.run(owner, chat, "create_agent", raman("Changed.")).await?;
    ensure!(says(&again, "of this name"), "{again}");
    // Two jobs at once: one makes it
    let twin = || w.run(owner, chat, "create_agent", json!({"name":"twin","description":"d","instructions":"i"}));
    let (a, b) = tokio::try_join!(twin(), twin())?;
    ensure!((a["created"] == true) != (b["created"] == true), "{a} {b}");
    let list = w.get(owner, "agents.list", json!({"session_id":chat.id})).await?;
    let list = list["agents"].as_array().context("agents")?;
    let mut names: Vec<_> = list.iter().map(|a| (a["name"].as_str(), a["instructions"].as_str())).collect();
    names.sort();
    ensure!(names == [(Some("raman"), Some("You read reports.")), (Some("twin"), Some("i"))], "{names:?}");
    let bad = json!({"name":"../x","description":"d","instructions":"i"});
    let bad = w.run(owner, chat, "create_agent", bad).await?;
    ensure!(bad["done"] == false, "{bad}");
    Ok(())
}

/// The model drafts and saves in a chat: the card has the whole text and the permissions, not only the id, and
/// only a yes saves
async fn through_the_chat(w: &World, owner: &Arc<Principal>, chat: &Chat) -> Result<()> {
    let draft = |name: &str| json!({"name":"draft_automation","arguments":{"flow":serde_json::from_str::<Value>(&flow(name)).unwrap()}});
    let save = |id: &str| json!({"name":"save_automation","arguments":{"draft":id}});
    let decide = |name: &'static str, yes: bool| async move {
        let asked = w.pending().await?;
        ensure!(asked.target.contains(name) && asked.target.contains("greeting"), "{asked:?}");
        w.decide(&asked.id, yes, None)
    };
    w.prepare(vec![draft("yes"), save("$draft"), json!("Saved it.")]);
    let ((stream, end), _) = tokio::try_join!(w.talk(owner, chat, "sandboxed"), decide("yes", true))?;
    let card = stream.lines().find(|l| l.contains("permission_request")).context("no card")?;
    ensure!(card.contains("automation:save") && card.contains("name: yes") && card.contains("greeting") && card.contains("permissions"), "{card}");
    println!("card: {card}");
    ensure!(w.saved(owner, chat).await?.contains(&"yes".to_owned()) && end == "My text.", "{stream}");
    ensure!(w.asked()[2].to_string().contains("how_to_run"), "the model reads how it is run");

    w.prepare(vec![draft("no"), save("$draft"), json!("Not saved.")]);
    let ((_, end), _) = tokio::try_join!(w.talk(owner, chat, "sandboxed"), decide("no", false))?;
    ensure!(!w.saved(owner, chat).await?.contains(&"no".to_owned()));
    ensure!(end.as_str().is_some_and(|e| e.contains("not saved")), "{end}");
    ensure!(w.asked()[2].to_string().contains("denied"), "{}", w.asked()[2]);

    w.prepare(vec![draft("late"), save("$draft"), json!("Not saved.")]);
    w.talk(owner, chat, "sandboxed").await?;
    ensure!(!w.saved(owner, chat).await?.contains(&"late".to_owned()));
    ensure!(w.asked()[2].to_string().contains("timed out"), "{}", w.asked()[2]);
    w.nothing_asks()?;

    // A call that cannot be done as it is goes back to the model, and the user is not asked
    for (bad, answer) in [(save("a1b2c3"), "no draft of this id"), (draft("yes"), "of this name")] {
        w.prepare(vec![bad, json!("I saved it.")]);
        let (stream, end) = w.talk(owner, chat, "sandboxed").await?;
        ensure!(!stream.contains("permission_request"), "{stream}");
        ensure!(w.asked()[1].to_string().contains(answer), "{answer}: {}", w.asked()[1]);
        ensure!(end["failed"] == "nothing_made", "a wrong word of the model must not look like a success: {end}");
    }

    w.prepare(vec![draft("full"), save("$draft"), json!("Saved it.")]);
    let (stream, _) = w.talk(owner, chat, "full_access").await?;
    ensure!(!stream.contains("permission_request"), "{stream}");
    ensure!(w.saved(owner, chat).await?.contains(&"full".to_owned()), "{stream}");
    Ok(())
}
