//! Who does a job that the voice gives out, and whether it is really done: one agent for each kind of work, a job
//! that waits for its agent, a wish that is not clear, and an agent that answers without its tool. The models are
//! stand-ins on local ports. Everything runs in a child of the test with a `CLUAIZ_HOME` of its own.
use super::{jobs_tests::{told, turn, Probe}, written_tests::{answer, provider}, *};
use crate::{cep::{methods, CallCtx}, voice::board::board};
use cluaiz_cep::{envelope::Meta as CallMeta, ApprovalStore, Engine, Limits, Meta, Principal, Scope, TaskStore};
use std::time::{Duration, Instant};

const HOME: &str = "CLUAIZ_VOICE_AGENTS_HOME";

fn call(with: &str, wish: &str, task: &str, name: &str) -> String {
    format!("start_job(with='{with}', wish='{wish}', task='{task}', title='{task}', agent='new', agent_name='{name}')")
}
/// The jobs of the chat, the first one first
fn jobs(chat: &str) -> Vec<Value> {
    let mut all = board().listed(chat, &[]);
    all.reverse();
    all
}
async fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(30), "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
#[tokio::test]
async fn one_agent_does_one_kind_of_work_and_uses_its_tool() {
    let Some(home) = std::env::var_os(HOME) else {
        let home = tempfile::tempdir().unwrap();
        let name = concat!(module_path!(), "::one_agent_does_one_kind_of_work_and_uses_its_tool");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name.split_once("::").unwrap().1, "--exact", "--nocapture"]).env("CLUAIZ_HOME", home.path()).env(HOME, home.path()).output().unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && out.contains("1 passed"), "{out}\n{}", String::from_utf8_lossy(&child.stderr));
        return;
    };
    // Takes the connection and says nothing: a job at work
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy = format!("http://{}/v1", silent.local_addr().unwrap());
    std::thread::spawn(move || silent.incoming().flatten().collect::<Vec<_>>());
    let mut providers = serde_json::Map::new();
    let mut sent = std::collections::HashMap::new();
    let mut add = |name: &'static str, answers: Vec<String>| {
        let (url, bodies) = provider(answers);
        providers.insert(name.into(), json!({"base_url":url,"auth":"none","models":{"m":{"context":32768,"tools":true}}}));
        sent.insert(name, bodies);
    };
    let last = || answer("Okay.", None);
    for (name, given) in [
        ("poem", call("writing", "clear", "Write a poem", "Poet")),
        ("speech", call("writing", "clear", "Draft a speech", "Speaker")),
        ("water", call("automations", "clear", "Remind me of water", "Builder")),
        ("named", call("agents", "clear", "Make a helper", "poet")),
        ("vague", call("writing", "unclear", "Something", "Writer")),
        ("bank", call("automations", "clear", "Sort my mail", "Maker")),
        ("bank2", call("automations", "clear", "Add a total", "Other")),
        ("text", call("writing", "clear", "Say hello", "Writer")),
    ] {
        add(name, vec![answer(&given, None), last()]);
    }
    add("lazy", ["I made it.", "It is made now.", "The total is there.", "Yes, it is.", "Hello."].map(|text| answer(text, None)).into());
    providers.insert("busy".into(), json!({"base_url":busy,"auth":"none","models":{"m":{"context":32768,"tools":true}}}));
    let config = std::path::Path::new(&home).join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("providers.json"), json!({ "providers": providers }).to_string()).unwrap();
    let work_with = |model: &str| {
        let mut chosen = cluaiz_security::PermissionSchema::default();
        chosen.chat_models.text = Some(model.into());
        std::fs::write(config.join("permission.json"), serde_json::to_string(&chosen).unwrap()).unwrap();
    };
    work_with("busy/m");

    let shared = work::Shared::default();
    let mut registry = methods::registry();
    registry.add("probe.turn", Meta::new(Scope::Exec, "One turn of the voice").example(json!({"session":"chat","model":"m"}), json!(true)), move |ctx, call, p: Probe| turn(ctx, call, p, shared.clone()));
    let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(32, 600_000, 600_000), Limits::default(), "Test", "0");
    let ctx = CallCtx { state: Arc::new(crate::AppState::new_test_state(std::env::temp_dir())), remote: false };
    let me = Arc::new(Principal::owner());
    let ask = async |method: &str, params: Value| engine.invoke(ctx.clone(), me.clone(), method, params.as_object().unwrap().clone(), CallMeta::default()).await.unwrap();
    let chat = ask("sessions.create", json!({"title":"Mine"})).await["id"].as_str().unwrap().to_owned();
    let say = async |name: &str| {
        ask("probe.turn", json!({"session":chat,"model":format!("{name}/m")})).await;
        told(&sent[name])[0].clone()
    };

    // More work of the same kind goes to the same agent, whatever the model calls it, and waits for it
    let first = say("poem").await;
    let second = say("speech").await;
    assert_eq!((&second["agent"], &second["agent_name"]), (&first["agent"], &json!("Poet")), "{second}");
    assert!(first["begins"].is_null() && second["begins"].is_string(), "{first} {second}");
    // Another kind of work has an agent of its own, and a name leads to its agent for any work
    let third = say("water").await;
    assert_eq!((third["agent"] != first["agent"], &third["agent_name"]), (true, &json!("Builder")));
    assert_eq!(say("named").await["agent"], first["agent"]);
    let queued = || jobs(&chat).iter().map(|j| j["queued"] == true).collect::<Vec<_>>();
    until("the first job of each agent begins", || queued() == [false, true, false, true]).await;
    // The next turn reads who is there, with the ID that reaches each
    let user = board().job(first["task_id"].as_str().unwrap()).unwrap().0.user;
    let note = standing(&chat, &user).unwrap();
    let id = first["agent"].as_str().unwrap();
    assert!(note.contains(&format!("- {id}: Poet, works with")) && note.contains("2 more waiting"), "{note}");

    // A wish nobody understood starts nothing, and the model learns that it has to ask
    let vague = say("vague").await;
    assert_eq!((&vague["reason"], jobs(&chat).len()), (&json!("unclear"), 4), "{vague}");

    // A job that waits can be stopped, and when the one before is stopped the next one begins
    let cancel = async |n: usize| ask("work.cancel", json!({"session_id":chat,"task_id":jobs(&chat)[n]["task_id"]})).await;
    cancel(3).await;
    assert_eq!((&jobs(&chat)[3]["status"], &jobs(&chat)[3]["queued"]), (&json!("cancelled"), &json!(false)));
    assert_eq!(jobs(&chat)[1]["queued"], true);
    cancel(0).await;
    until("the second job begins", || jobs(&chat)[1]["queued"] == false).await;
    cancel(1).await;
    cancel(2).await;

    // An agent that says it did the work and called nothing is asked once more. Then the job has failed
    work_with("lazy/m");
    let chat2 = ask("sessions.create", json!({"title":"Next"})).await["id"].as_str().unwrap().to_owned();
    let say = async |name: &str| {
        ask("probe.turn", json!({"session":chat2,"model":format!("{name}/m")})).await;
        let count = jobs(&chat2).len();
        until("the job ends", || jobs(&chat2)[count - 1]["status"] != "working").await;
        jobs(&chat2)[count - 1].clone()
    };
    let asked = |n: usize| sent["lazy"].lock().unwrap()[n].clone();
    let job = say("bank").await;
    assert_eq!((&job["status"], &job["reason"], &job["with"]), (&json!("failed"), &json!("tool_not_used"), &json!("automations")), "{job}");
    assert!(asked(0).contains("This task is done with draft_automation") && !asked(0).contains("You answered without using"), "{}", asked(0));
    assert!(asked(1).contains("You answered without using draft_automation"), "{}", asked(1));
    // More work for it may be answered from what it did before, and the report says that it used nothing
    let job = say("bank2").await;
    assert_eq!((&job["status"], &job["agent_name"]), (&json!("completed"), &json!("Maker")), "{job}");
    assert!(job["result"].as_str().unwrap().ends_with("(No tool was used in this job.)"), "{job}");
    // A text needs no tool
    let job = say("text").await;
    assert_eq!((&job["result"], sent["lazy"].lock().unwrap().len()), (&json!("Hello."), 5), "{job}");
}
