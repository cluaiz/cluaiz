//! Jobs that a turn of the voice gives out, up to the real start of each job: how many run, for whom, and what
//! the model is told when one cannot start. The provider of the jobs never answers, so they stay at work.
//! Everything runs in a child of the test with a `CLUAIZ_HOME` of its own.
use super::{super::{models::Models, pipeline::request}, written_tests::{answer, provider}, *};
use crate::{cep::{methods, CallCtx}, handlers::chat::{chat_completions, given::turn_text}, voice::board::board};
use axum::{extract::State, Json};
use cluaiz_cep::{envelope::Meta as CallMeta, ApprovalStore, Engine, Limits, Meta, OnDenied, Principal, Scope, TaskStore};
use std::time::Duration;

const HOME: &str = "CLUAIZ_VOICE_JOBS_HOME";

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub(super) struct Probe {
    session: String,
    model: String,
}
fn written(task: &str) -> String {
    format!("start_job(with='writing', wish='clear', task='{task}', title='{task}', agent='new', agent_name='{task}')")
}
/// One turn of the voice in `session`, asked by the caller. Returns whether the caller may open the chat
pub(super) async fn turn(ctx: CallCtx, call: Call, p: Probe, jobs: work::Shared) -> Result<Value, CepError> {
    // The owner as the call began with it: what another user would need to reach the chat
    let owner = Owner { principal: call.principal.id.clone(), organization: "org_u_owner".into(), project: None, chat: p.session.clone() };
    let owner = super::super::access::owner(&call, &p.session, &policy::WORK).await.unwrap_or(owner);
    let desk = Desk { hub: Arc::default(), jobs, ctx: ctx.clone() };
    let body = json!({"model":p.model,"messages":[{"role":"user","content":"Start the work"}],"storage":"none","tool_search":false,"stream":false,"parallel_tool_calls":true});
    let mut req: ExternalChatRequest = serde_json::from_value(body).unwrap();
    req.turn_tools = Some(Arc::new(functions(&desk, &call, &owner, &Tools::default(), true, Arc::default())));
    let (chat, mut text, out) = turn_text();
    req.turn_text = Some(chat.knowing(names(&req), &["start_job"]));
    let voice = tokio::spawn(async move {
        while let Some(Some(_)) = text.recv().await {}
        out.whole();
    });
    let reply = tokio::time::timeout(Duration::from_secs(60), Box::pin(chat_completions(State(ctx.state.clone()), Json(req)))).await.expect("the turn ends");
    voice.await.unwrap();
    Ok(json!(reply.status().is_success()))
}
/// What a spoken turn gives the model with one slot and with two, for an installed model and a provider's: its
/// instruction, and whether there is a function in it
async fn offers(ctx: CallCtx, call: Call, session: String, jobs: work::Shared) -> Result<Value, CepError> {
    let owner = super::super::access::owner(&call, &session, &policy::WORK).await?;
    let desk = Desk { hub: Arc::default(), jobs, ctx };
    let mut offers = vec![];
    for (slots, cloud) in [(1, false), (2, false), (1, true)] {
        let mut settings = cluaiz_core::Settings::current();
        settings.serving.slots = slots;
        cluaiz_core::Settings::update(settings).unwrap();
        let m = Models {
            settings: serde_json::from_value(json!({"stt":"a","chat":"busy/m","tts":"c","voice":"d","language":"en"})).unwrap(),
            cloud, explicit: false, speak: true, paced: false, coverage: json!({}), stt_language: "en".into(), tts_language: "en".into(), heard: Vec::new(),
        };
        let req = request(&desk, &call, &owner, &m, true, &Arc::default()).await?;
        offers.push(json!([req.turn_instruction, req.turn_tools.is_some(), req.tool_choice, m.no_jobs(slots)]));
    }
    Ok(json!(offers))
}
/// What the functions answered, as the model got it in its second request
pub(super) fn told(sent: &Arc<Mutex<Vec<String>>>) -> Vec<Value> {
    let body: Value = serde_json::from_str(&sent.lock().unwrap()[1]).unwrap();
    let results = body["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool");
    results.map(|m| serde_json::from_str(m["content"].as_str().unwrap()).unwrap()).collect()
}
#[tokio::test]
async fn jobs_start_up_to_the_limit_and_only_for_the_user_of_the_chat() {
    let Some(home) = std::env::var_os(HOME) else {
        let home = tempfile::tempdir().unwrap();
        let name = concat!(module_path!(), "::jobs_start_up_to_the_limit_and_only_for_the_user_of_the_chat");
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
    let last = || answer("Okay.", None);
    let six: Vec<_> = ["Apple", "Bread", "Cheese", "Dates", "Eggs", "Figs"].map(written).into();
    let mut providers = serde_json::Map::new();
    let mut sent = std::collections::HashMap::new();
    providers.insert("busy".into(), json!({"base_url":busy,"auth":"none","models":{"m":{"context":32768,"tools":true}}}));
    for (name, answers) in [
        ("other", vec![answer(&written("Steal"), None), last()]),
        ("same", vec![answer("", Some("Tell a story")), answer("", Some("tell a  story.")), last()]),
        ("six", vec![answer(&six.join("\n"), None), last()]),
        ("more", vec![answer(&written("Grapes"), None), last()]),
    ] {
        let (url, bodies) = provider(answers);
        providers.insert(name.into(), json!({"base_url":url,"auth":"none","models":{"m":{"context":32768,"tools":true}}}));
        sent.insert(name, bodies);
    }
    let config = std::path::Path::new(&home).join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("providers.json"), json!({ "providers": providers }).to_string()).unwrap();
    let mut chosen = cluaiz_security::PermissionSchema::default();
    chosen.chat_models.text = Some("busy/m".into());
    std::fs::write(config.join("permission.json"), serde_json::to_string(&chosen).unwrap()).unwrap();

    let jobs = work::Shared::default();
    let mut registry = methods::registry();
    registry.add("probe.turn", Meta::new(Scope::Exec, "One turn of the voice").example(json!({"session":"chat","model":"m"}), json!(true)), move |ctx, call, p: Probe| turn(ctx, call, p, jobs.clone()));
    let shared = work::Shared::default();
    registry.add("probe.offers", Meta::new(Scope::Exec, "What a turn offers the model").example(json!({"session":"chat","model":"m"}), json!([])), move |ctx, call, p: Probe| offers(ctx, call, p.session, shared.clone()));
    let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(32, 600_000, 600_000), Limits::default(), "Test", "0");
    let ctx = CallCtx { state: Arc::new(crate::AppState::new_test_state(std::env::temp_dir())), remote: false };
    let me = Arc::new(Principal::owner());
    let you = Arc::new(Principal { id: "token:you".into(), user: "u_token_you".into(), scopes: Scope::ALL.to_vec(), roots: None, on_denied: OnDenied::Error, owner: false, groups: None });
    let ask = async |who: &Arc<Principal>, method: &str, params: Value| {
        engine.invoke(ctx.clone(), who.clone(), method, params.as_object().unwrap().clone(), CallMeta::default()).await
    };
    let mine = ask(&me, "sessions.create", json!({"title":"Mine"})).await.unwrap()["id"].as_str().unwrap().to_owned();
    let running = |chat: &str| board().listed(chat, &[]).iter().filter(|j| j["status"] == "working").count();

    // Somebody else, in my chat: nothing starts, and the model learns why
    ask(&you, "probe.turn", json!({"session":mine,"model":"other/m"})).await.unwrap();
    assert_eq!((running(&mine), &told(&sent["other"])[0]["done"]), (0, &json!(false)), "{:?}", told(&sent["other"]));

    // The same work a second time in one turn
    ask(&me, "probe.turn", json!({"session":mine,"model":"same/m"})).await.unwrap();
    assert_eq!(running(&mine), 1, "one piece of work was started twice in one turn");

    // Six in one answer, with one at work already: three more start, and the others are refused with the reason
    ask(&me, "probe.turn", json!({"session":mine,"model":"six/m"})).await.unwrap();
    let results = told(&sent["six"]);
    assert_eq!((running(&mine), results.len()), (4, 6), "{results:?}");
    assert_eq!(results.iter().filter(|r| r["started"] == true).count(), 3);
    assert!(results[3..].iter().all(|r| r["reason"] == "job_limit"), "{results:?}");

    // The limit is one of the user, not of the chat
    let next = ask(&me, "sessions.create", json!({"title":"Next"})).await.unwrap()["id"].as_str().unwrap().to_owned();
    ask(&me, "probe.turn", json!({"session":next,"model":"more/m"})).await.unwrap();
    assert_eq!((running(&next), &told(&sent["more"])[0]["reason"]), (0, &json!("job_limit")));

    // One slot: a call holds it, so an installed model gets no function, and words to tell the user why. With two
    // slots, and for a provider's model, the work can start
    let offers = ask(&me, "probe.offers", json!({"session":next,"model":"m"})).await.unwrap();
    let why = policy::background(1).unwrap_err().message;
    let has = |n: usize, text: &str| offers[n][0].as_str().unwrap().contains(text);
    assert_eq!((has(0, &why), &offers[0][1], &offers[0][2]), (true, &json!(false), &json!("none")), "{}", offers[0]);
    assert!(!has(0, "start_job"), "{}", offers[0]);
    assert!(offers[0][0].as_str().unwrap().ends_with(cluaiz_core::prompts::text("voice.jobs_off_last").trim()), "{}", offers[0]);
    // The client can show it, whatever the model says
    assert_eq!(offers[0][3], json!({"reason":"needs_2_slots","message":why}));
    assert_eq!((&offers[1][3], &offers[2][3]), (&Value::Null, &Value::Null));
    for n in [1, 2] {
        assert_eq!((has(n, &why), has(n, "start_job"), &offers[n][1]), (false, true, &json!(true)), "{}", offers[n]);
        assert!(offers[n][0].as_str().unwrap().ends_with(cluaiz_core::prompts::text("voice.jobs_first").trim()), "{}", offers[n]);
    }

    // One slot still leaves work: an agent of the chat with a provider's model, and the jobs the chat has
    ask(&me, "agents.set", json!({"session_id":next,"name":"away","model":"more/m","description":"Works elsewhere","instructions":"Work"})).await.unwrap();
    for chat in [&next, &mine] {
        let offers = ask(&me, "probe.offers", json!({"session":chat,"model":"m"})).await.unwrap();
        assert_eq!(offers[0][1], true, "{}", offers[0]);
    }
}
