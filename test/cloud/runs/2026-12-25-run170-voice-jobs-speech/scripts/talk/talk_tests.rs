//! Scripted conversations through the real turn of a call (instructions, functions, note, answer, the check after
//! it), with an open model that a local server runs. Jobs are real; their agents answer from a stand-in.
//! TALK_HOME: home, TALK_MODEL: provider/model, TALK_IN: conversations, TALK_OUT: results, TALK_N: repeats
use super::{super::{models::Models, pipeline::request, recheck}, *};
use crate::{cep::{methods, CallCtx}, handlers::chat::{chat_completions, given::turn_text}, voice::{board::board, leases::Lease}};
use axum::{extract::State, Json};
use cluaiz_cep::{envelope::Meta as CallMeta, ApprovalStore, Engine, Limits, Meta, Principal, Scope, TaskStore};
use std::{io::{Read, Write}, time::{Duration, Instant}};

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Probe {
    session: String,
    said: String,
    language: String,
}
/// Reads one request and gives an answer made from its body
fn serve(answers: impl Fn(&Value) -> Option<String> + Send + Sync + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let answers = Arc::new(answers);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let answers = answers.clone();
            std::thread::spawn(move || {
                let (mut request, mut buffer) = (Vec::new(), [0u8; 65536]);
                let body = loop {
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    request.extend_from_slice(&buffer[..read]);
                    let head = request.windows(4).position(|w| w == b"\r\n\r\n");
                    if let Some(at) = head {
                        let text = String::from_utf8_lossy(&request[..at]).to_ascii_lowercase();
                        let length = text.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse::<usize>().ok()).unwrap_or(0);
                        if request.len() >= at + 4 + length {
                            break serde_json::from_slice(&request[at + 4..]).unwrap_or(Value::Null);
                        }
                    }
                    if read == 0 {
                        return;
                    }
                };
                match answers(&body) {
                    Some(body) => {
                        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = stream.write_all((head + &body).as_bytes());
                    }
                    None => std::thread::sleep(Duration::from_secs(3600)),
                }
            });
        }
    });
    url
}
fn chunks(delta: Value, end: &str) -> String {
    let chunk = |delta: Value, end: Value| format!("data: {}\n\n", json!({"choices":[{"index":0,"delta":delta,"finish_reason":end}]}));
    chunk(delta, Value::Null) + &chunk(json!({}), json!(end)) + "data: [DONE]\n\n"
}
/// The agents of the jobs: a call of a tool, then a report
fn agent(body: &Value) -> Option<String> {
    let called = body["messages"].as_array().is_some_and(|m| m.last().is_some_and(|m| m["role"] == "tool"));
    Some(if called {
        chunks(json!({"role":"assistant","content":"I have finished the task. I found three good options and kept everything in my notes: names, prices, times and reviews. The text or the automation that was asked for is ready too."}), "stop")
    } else {
        chunks(json!({"role":"assistant","tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"web-search","arguments":"{\"none\":1}"}}]}), "tool_calls")
    })
}
async fn turn(ctx: CallCtx, call: Call, p: Probe, jobs: work::Shared) -> Result<Value, CepError> {
    let owner = super::super::access::owner(&call, &p.session, &policy::WORK).await?;
    let desk = Desk { hub: Arc::default(), jobs, ctx: ctx.clone() };
    let m = Models {
        settings: serde_json::from_value(json!({"stt":"a","chat":std::env::var("TALK_MODEL").unwrap(),"tts":"c","voice":"d","language":p.language})).unwrap(),
        cloud: true, explicit: false, speak: true, paced: false, coverage: json!({}), stt_language: p.language.clone(), tts_language: p.language.clone(),
    };
    let began = Instant::now();
    let seen = Arc::<Seen>::default();
    let _ = seen.said.set(p.said.clone());
    let mut req = request(&desk, &call, &owner, &m, true, &seen).await?;
    let calls = Arc::<Mutex<Vec<Value>>>::default();
    let own = Arc::try_unwrap(req.turn_tools.take().unwrap()).ok().unwrap();
    let (run, kept) = (Arc::new(own.run), calls.clone());
    req.turn_tools = Some(Arc::new(TurnTools {
        run: Box::new(move |f, g| {
            let (run, kept) = (run.clone(), kept.clone());
            Box::pin(async move {
                let back = run(f.clone(), g.clone()).await;
                kept.lock().unwrap().push(json!({"function":f,"given":g,"back":serde_json::from_str::<Value>(&back).unwrap_or(json!(back))}));
                back
            })
        }),
        ..own
    }));
    let (chat, mut text, out) = turn_text();
    req.turn_text = Some(chat.knowing(names(&req), &["start_job"]));
    req.turn_note = standing(&owner.chat, &user_of(&call));
    let note = req.turn_note.clone();
    req.messages = vec![serde_json::from_value(json!({"role":"user","content":p.said})).unwrap()];
    let spoken = Arc::<Mutex<String>>::default();
    let heard = spoken.clone();
    let voice = tokio::spawn(async move {
        while let Some(Some(more)) = text.recv().await {
            out.add(&more);
            heard.lock().unwrap().push_str(&more);
        }
        out.whole();
    });
    let reply = Box::pin(chat_completions(State(ctx.state.clone()), Json(req))).await;
    let status = reply.status().as_u16();
    let bytes = axum::body::to_bytes(reply.into_body(), 1 << 22).await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let answer = body["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_owned();
    // A turn that failed leaves its text open
    let _ = tokio::time::timeout(Duration::from_secs(2), voice).await;
    let spoken = spoken.lock().unwrap().clone();
    let answered = began.elapsed().as_millis() as u64;
    let before = board().listed(&owner.chat, &[]).len();
    let mut checked = false;
    if status == 200 && !seen.used.load(Ordering::Acquire) && !recheck::asks(&answer) {
        checked = true;
        let (done, made) = tokio::sync::oneshot::channel();
        drop(done);
        let lease = Lease { call: uuid::Uuid::new_v4(), client: uuid::Uuid::new_v4() };
        recheck::Turn { desk, call: call.clone(), owner: owner.clone(), lease, models: m, question: p.said.clone(), stand: Arc::default(), made }.run().await;
    }
    let after = board().listed(&owner.chat, &[]);
    let all = calls.lock().unwrap().clone();
    Ok(json!({"said":p.said,"status":status,"error":body["error"],"answer":answer,"spoken":spoken,"asks":recheck::asks(&answer),"note":note,"calls":all,"checked":checked,
        "by_check":after.len()-before,"jobs":after.iter().rev().map(|j| json!({"task_id":j["task_id"],"title":j["title"],"agent":j["agent"],"agent_name":j["agent_name"],"status":j["status"],"with":j["with"]})).collect::<Vec<_>>(),
        "ms":answered}))
}
#[tokio::test(flavor = "multi_thread")]
async fn conversations() {
    let home = std::env::var("TALK_HOME").expect("TALK_HOME");
    let home = std::path::Path::new(&home);
    let server = std::env::var("TALK_SERVER").unwrap();
    let (name, model) = std::env::var("TALK_MODEL").map(|m| m.split_once('/').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap()).unwrap();
    let mut providers = serde_json::Map::new();
    let of = |url: String, model: &str| json!({"base_url":url,"auth":"none","models":{model:{"context":32768,"tools":true}}});
    providers.insert(name, of(server, &model));
    providers.insert("done".into(), of(serve(agent), "m"));
    providers.insert("busy".into(), of(serve(|_| None), "m"));
    std::fs::create_dir_all(home.join("config")).unwrap();
    std::fs::write(home.join("config/providers.json"), json!({ "providers": providers }).to_string()).unwrap();
    let script: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(std::env::var("TALK_IN").unwrap()).unwrap()).unwrap();
    let repeats: usize = std::env::var("TALK_N").unwrap().parse().unwrap();
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var("TALK_OUT").unwrap()).unwrap();

    let jobs = work::Shared::default();
    let mut registry = methods::registry();
    registry.add("probe.turn", Meta::new(Scope::Exec, "One turn of the voice").example(json!({"session":"chat","said":"m","language":"en"}), json!(true)), move |ctx, call, p: Probe| turn(ctx, call, p, jobs.clone()));
    let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(32, 6_000_000, 6_000_000), Limits::default(), "Test", "0");
    let ctx = CallCtx { state: Arc::new(crate::AppState::new_test_state(std::env::temp_dir())), remote: false };
    let me = Arc::new(Principal::owner());
    let ask = async |method: &str, params: Value| engine.invoke(ctx.clone(), me.clone(), method, params.as_object().unwrap().clone(), CallMeta::default()).await;
    for n in 0..repeats {
        for talk in &script {
            let mut chosen = cluaiz_security::PermissionSchema::default();
            chosen.chat_models.text = Some(format!("{}/m", talk["agents"].as_str().unwrap()));
            chosen.agent_security_mode = serde_json::from_value(json!("full_access")).unwrap();
            std::fs::write(home.join("config/permission.json"), serde_json::to_string(&chosen).unwrap()).unwrap();
            let chat = ask("sessions.create", json!({"title":"Talk"})).await.unwrap()["id"].as_str().unwrap().to_owned();
            let mut turns = vec![];
            for said in talk["turns"].as_array().unwrap() {
                let seen = ask("probe.turn", json!({"session":chat,"said":said,"language":talk["speech"]})).await;
                turns.push(seen.unwrap_or_else(|e| json!({"error":format!("{e:?}")})));
                let open = || board().listed(&chat, &[]).iter().any(|j| j["status"] == "working");
                let began = Instant::now();
                while talk["agents"] == "done" && open() && began.elapsed() < Duration::from_secs(30) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                if talk["agents"] == "done" {
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                }
            }
            let left = board().listed(&chat, &[]);
            for job in left.iter().filter(|j| j["status"] == "working") {
                let _ = ask("work.cancel", json!({"session_id":chat,"task_id":job["task_id"]})).await;
            }
            writeln!(out, "{}", json!({"id":talk["id"],"kind":talk["kind"],"lang":talk["lang"],"n":n,"turns":turns})).unwrap();
        }
    }
}
