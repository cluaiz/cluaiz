//! `start_job` written as text, through a whole chat turn with the functions of a call: what runs, what is
//! asked and what is spoken. A provider on a local port gives fixed answers, so no model and no key is needed.
//! The turns run in a child of the test with a `CLUAIZ_HOME` of its own.
use super::*;
use crate::handlers::chat::{chat_completions, given::turn_text};
use axum::{extract::State, Json};
use std::{io::{Read, Write}, time::Duration};

const HOME: &str = "CLUAIZ_WRITTEN_CALLS_HOME";
const NEWS: &str = "start_job(with='web-search', wish='clear', task='Find the current AI news', title='AI news', agent='new', agent_name='News')";
const FIRMS: &str = "start_job(with='web-search', wish='clear', task='How businesses use AI, and its supply and demand', title='AI in business', agent='new', agent_name='Research')";

/// Answers request n with `answers[n]` and keeps each request's body
pub(super) fn provider(answers: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let bodies = Arc::<Mutex<Vec<String>>>::default();
    let kept = bodies.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (index, mut stream) in listener.incoming().flatten().enumerate() {
            let (mut request, mut buffer) = (Vec::new(), [0u8; 8192]);
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request);
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, _)| {
                    let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
                    request.len() >= head.len() + 4 + length.unwrap_or(0)
                });
                if read == 0 || whole {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request);
            kept.lock().unwrap().push(text.split_once("\r\n\r\n").map(|(_, body)| body.to_owned()).unwrap_or_default());
            let body = &answers[index.min(answers.len() - 1)];
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all((head + body).as_bytes());
        }
    });
    (url, bodies)
}
/// An answer with text and, when `real` is there, a proper call of `start_job`
pub(super) fn answer(text: &str, real: Option<&str>) -> String {
    let mut delta = json!({"role":"assistant","content":text});
    if let Some(task) = real {
        let given = json!({"with":"web-search","wish":"clear","task":task,"title":"Work","agent":"new","agent_name":"Research"}).to_string();
        delta["tool_calls"] = json!([{"index":0,"id":"c1","type":"function","function":{"name":"start_job","arguments":given}}]);
    }
    let chunk = |delta: Value, end: Value| format!("data: {}\n\n", json!({"choices":[{"index":0,"delta":delta,"finish_reason":end}]}));
    chunk(delta, Value::Null) + &chunk(json!({}), json!(if real.is_some() { "tool_calls" } else { "stop" })) + "data: [DONE]\n\n"
}
struct Seen {
    /// The tasks that were started
    ran: Vec<String>,
    spoken: String,
    /// What was asked for, and how many tasks had been started by then
    asked: Vec<(String, usize)>,
    sent: Vec<Value>,
}
/// One turn of a call. `asks`: the user is asked for `start_job` and answers this
async fn turn(name: &str, sent: &Arc<Mutex<Vec<String>>>, said: Value, asks: Option<bool>) -> Seen {
    let tools = Tools { list: vec![("web-search".into(), "Searches the web and reads pages".into())], more: false };
    let ran = Arc::<Mutex<Vec<String>>>::default();
    let started = ran.clone();
    let own = TurnTools {
        schemas: schemas(&tools),
        only: true,
        asks: if asks.is_some() { |_, _| Some("jobs:start") } else { |_, _| None },
        check: None,
        run: Box::new(move |function, given| {
            assert_eq!(function, "start_job");
            started.lock().unwrap().push(given["task"].as_str().unwrap().to_owned());
            Box::pin(async { json!({"started":true}).to_string() })
        }),
    };
    let body = json!({"model":format!("{name}/m"),"messages":said,"storage":"none","tool_search":false,"stream":false,"approval_mode":"strict"});
    let mut req: ExternalChatRequest = serde_json::from_value(body).unwrap();
    req.turn_tools = Some(Arc::new(own));
    let (chat, mut written, out) = turn_text();
    req.turn_text = Some(chat.knowing(names(&req), &["start_job"]));
    let voice = tokio::spawn(async move {
        let mut spoken = String::new();
        while let Some(Some(text)) = written.recv().await {
            out.add(&text);
            spoken.push_str(&text);
        }
        out.whole();
        spoken
    });
    let state = Arc::new(crate::AppState::new_test_state(std::env::temp_dir()));
    let asked = Arc::<Mutex<Vec<(String, usize)>>>::default();
    let user = tokio::spawn({
        let (state, asked, ran) = (state.clone(), asked.clone(), ran.clone());
        async move {
            loop {
                for approval in state.cep.shared().approvals.pending() {
                    // Time for a call that would not wait
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let before = ran.lock().unwrap().len();
                    asked.lock().unwrap().push((approval.method.clone(), before));
                    state.cep.shared().approvals.decide(&approval.id, asks == Some(true), None).unwrap();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    });
    let reply = tokio::time::timeout(Duration::from_secs(60), Box::pin(chat_completions(State(state), Json(req)))).await.expect("the turn ends");
    assert!(reply.status().is_success(), "{name}: {}", reply.status());
    user.abort();
    let sent = sent.lock().unwrap().iter().map(|body| serde_json::from_str(body).unwrap()).collect();
    let (ran, asked) = (ran.lock().unwrap().clone(), asked.lock().unwrap().clone());
    Seen { ran, spoken: voice.await.unwrap(), asked, sent }
}
#[tokio::test]
async fn work_that_is_given_out_in_plain_text_starts_once_and_only_when_it_is_meant() {
    let Some(home) = std::env::var_os(HOME) else {
        let home = tempfile::tempdir().unwrap();
        let name = concat!(module_path!(), "::work_that_is_given_out_in_plain_text_starts_once_and_only_when_it_is_meant");
        let name = name.split_once("::").unwrap().1;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"]).env("CLUAIZ_HOME", home.path()).env(HOME, home.path()).output().unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && out.contains("1 passed"), "{out}\n{}", String::from_utf8_lossy(&child.stderr));
        return;
    };
    let last = || answer("Okay, two people are on it.", None);
    let quoted = format!("Read this to me: {NEWS}");
    let scripts = [
        ("two", vec![answer(&format!("{NEWS}\n{FIRMS}\nBoth are running already."), None), last()]),
        ("yes", vec![answer(NEWS, None), last()]),
        ("no", vec![answer(NEWS, None), last()]),
        ("both", vec![answer(NEWS, Some("Find the current AI news")), last()]),
        ("again", vec![answer("", Some("Find the current AI news")), answer(&format!("{NEWS}\nSomeone is on it."), None), last()]),
        ("quote", vec![answer(&format!("It says:\n\n{NEWS}\nThat is all."), None), last()]),
        ("read", vec![answer(&format!("Here it is.\n{NEWS}\nThat is all."), None), last()]),
        ("code", vec![answer(&format!("It looks like this.\n```\n{NEWS}\n```"), None), last()]),
        ("tool", vec![answer("I look it up.\ncall web-search\nOne moment.", None), last()]),
        ("part", vec![answer("Okay.\nstart_job(task='Find the current AI news')\nOne moment.", None), last()]),
    ];
    let mut providers = serde_json::Map::new();
    let mut sent = std::collections::HashMap::new();
    for (name, answers) in scripts {
        let (url, bodies) = provider(answers);
        providers.insert(name.into(), json!({"base_url":url,"auth":"none","models":{"m":{"context":32768,"tools":true}}}));
        sent.insert(name, bodies);
    }
    let config = std::path::Path::new(&home).join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("providers.json"), json!({ "providers": providers }).to_string()).unwrap();
    let words = |text: &str| json!([{"role":"user","content":text}]);

    // The words of a real call, as the recognition wrote them
    let call = json!([
        {"role":"user","content":"You can assign multiple agent for me, my work."},
        {"role":"assistant","content":"Sure. What should they do?"},
        {"role":"user","content":"you assign to agent for research and one is assigned search of AI news, what currently AI News are currently having. How businesses implementing AI? And how much implemented work it demands supply second Agent"},
    ]);
    let seen = turn("two", &sent["two"], call, None).await;
    assert_eq!(seen.ran, ["Find the current AI news", "How businesses use AI, and its supply and demand"]);
    assert_eq!(seen.spoken, "Okay, two people are on it.", "nothing of the calls, and nothing said before they ran");
    let offered: Vec<_> = seen.sent[0]["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert_eq!(offered, ["start_job", "list_jobs", "stop_job"]);
    let back: Vec<_> = seen.sent[1]["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!(back.len(), 2, "the model gets both results: {}", seen.sent[1]);

    // The same question to the user as for a proper call, and nothing runs before the answer or after a no
    let seen = turn("yes", &sent["yes"], words("Look for AI news"), Some(true)).await;
    assert_eq!((seen.asked, seen.ran.len()), (vec![("engine:start_job".to_owned(), 0)], 1));
    let seen = turn("no", &sent["no"], words("Look for AI news"), Some(false)).await;
    assert_eq!((seen.asked, seen.ran.len()), (vec![("engine:start_job".to_owned(), 0)], 0));

    // Once: beside the proper call, and after it
    for name in ["both", "again"] {
        let seen = turn(name, &sent[name], words("Look for AI news"), None).await;
        assert_eq!(seen.ran.len(), 1, "{name}: {:?}", seen.ran);
        assert!(!seen.spoken.contains("start_job"), "{name}: {}", seen.spoken);
    }
    // A quotation, an example, the name of a tool and a call that is not whole start nothing, and the text stays
    for (name, said, spoken) in [
        ("quote", "Read it", "It says:\n\nThat is all.".to_owned()),
        ("read", quoted.as_str(), "Here it is.\nThat is all.".to_owned()),
        ("code", "How does it look?", format!("It looks like this.\n```\n{NEWS}\n```")),
        ("tool", "Look for AI news", "I look it up.\nOne moment.".to_owned()),
        ("part", "Look for AI news", "Okay.\nOne moment.".to_owned()),
    ] {
        let seen = turn(name, &sent[name], words(said), None).await;
        assert!(seen.ran.is_empty() && seen.sent.len() == 1, "{name}: {:?}", seen.ran);
        assert_eq!(seen.spoken, spoken, "{name}");
    }
}
