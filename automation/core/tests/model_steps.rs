//! `ask` and `agent` with a chat (`session`), files (`attachments`), tools on `ask` and
//! `tool_search`; a tool step's `settings`; the Engine routes of a `call` step; an unknown step
//! kind. A host around the test host (tests/common) adds chats and the chat's tool search.

mod common;

use async_trait::async_trait;
use cluaiz_automation::host::{AskAnswer, AskRequest, Catalog, ChatEnd, ChatSession, NodeInfo, OwnerAnswer, OwnerQuestion, RunInfo, StepHost};
use cluaiz_automation::journal::{self, RunStatus};
use cluaiz_automation::run::Runner;
use cluaiz_automation::AutomationError;
use common::*;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Two installed tools besides the test host's: `plugin:notes/find` is what the tool search finds
struct Installed;
impl Catalog for Installed {
    fn tool(&self, name: &str) -> Option<NodeInfo> {
        TestCatalog.tool(name).map(|info| NodeInfo { description: Some(format!("{name} does it")), ..info })
    }
    fn method(&self, name: &str) -> Option<NodeInfo> {
        TestCatalog.method(name)
    }
    fn names(&self) -> Vec<String> {
        ["plugin:notes/find", "plugin:notes/delete", "mcp:web/send", "mcp:x/echo"].map(String::from).to_vec()
    }
    fn model_installed(&self, _: &str) -> Option<bool> {
        None
    }
}

/// The test host, plus chats: `existing` is a chat with two messages; any other name is new
struct ChatHost {
    inner: TestHost,
    opened: Mutex<Vec<String>>,
    /// How each step that asked more than once ended in its chat
    ended: Mutex<Vec<ChatEnd>>,
    /// Read attachments as content parts (as the Engine does), counting the reads
    parts: bool,
    reads: Mutex<usize>,
}

#[async_trait]
impl StepHost for ChatHost {
    async fn call(&self, run: &RunInfo, method: &str, params: Value) -> Result<Value, AutomationError> {
        if method == "tools.discover" {
            self.inner.calls.lock().unwrap().push((method.to_string(), params.clone()));
            return Ok(json!({ "candidates": [{ "id": "notes", "category": "plugin" }, { "id": "web", "category": "mcp" }] }));
        }
        self.inner.call(run, method, params).await
    }
    async fn ask(&self, run: &RunInfo, request: AskRequest) -> Result<AskAnswer, AutomationError> {
        self.inner.ask(run, request).await
    }
    async fn open_chat(&self, _run: &RunInfo, name: &str) -> Result<ChatSession, AutomationError> {
        self.opened.lock().unwrap().push(name.to_string());
        Ok(match name {
            "existing" => ChatSession { id: "s_old".into(), history: vec![json!({ "role": "user", "content": "My name is Asha." }), json!({ "role": "assistant", "content": "Hello Asha." })], new: false },
            _ => ChatSession { id: "s_new".into(), history: Vec::new(), new: true },
        })
    }
    async fn approval(&self, run: &RunInfo, question: OwnerQuestion) -> Result<OwnerAnswer, AutomationError> {
        self.inner.approval(run, question).await
    }
    async fn end_chat(&self, _run: &RunInfo, end: ChatEnd) -> Result<(), AutomationError> {
        self.ended.lock().unwrap().push(end);
        Ok(())
    }
    async fn attachment_parts(&self, _run: &RunInfo, sources: &[String], text: &str) -> Result<Option<Value>, AutomationError> {
        if !self.parts {
            return Ok(None);
        }
        *self.reads.lock().unwrap() += 1;
        let mut parts: Vec<Value> = sources.iter().map(|s| json!({ "type": "file_url", "file_url": { "url": s } })).collect();
        parts.push(json!({ "type": "text", "text": text }));
        Ok(Some(Value::Array(parts)))
    }
    fn catalog(&self) -> &dyn Catalog {
        &Installed
    }
}

struct Chats {
    _dir: tempfile::TempDir,
    paths: journal::Paths,
    host: Arc<ChatHost>,
}

fn chats() -> Chats {
    let dir = tempfile::tempdir().unwrap();
    let paths = journal::Paths::folder(dir.path().join("automations"));
    Chats { _dir: dir, paths, host: Arc::new(ChatHost { inner: TestHost::default(), opened: Mutex::default(), ended: Mutex::default(), parts: false, reads: Mutex::default() }) }
}

fn chats_reading_parts() -> Chats {
    let mut c = chats();
    Arc::get_mut(&mut c.host).unwrap().parts = true;
    c
}

async fn run_in(c: &Chats, request: cluaiz_automation::run::RunRequest) -> journal::RunRecord {
    let runner = Runner::new(c.host.clone(), c.paths.clone());
    let created = runner.create(request).unwrap();
    runner.execute(created, Arc::new(AtomicBool::new(false)), no_events()).await
}

fn records(c: &Chats, run: &journal::RunRecord) -> Vec<journal::StepRecord> {
    journal::read_journal(&c.paths, run).unwrap().finished
}

#[tokio::test]
async fn ask_with_a_new_chat_starts_it_with_the_step_and_keeps_the_exchange() {
    let c = chats();
    let done = run_in(&c, request(automation(json!([{ "id": "a", "ask": "Remember: the code is 42.", "session": "daily-notes" }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    assert_eq!(*c.host.opened.lock().unwrap(), ["daily-notes"]);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks[0].session.as_deref(), Some("s_new"));
    let roles: Vec<&str> = asks[0].messages.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user"]);
    assert_eq!(asks[0].messages[1]["content"], "Remember: the code is 42.");
    assert_eq!(records(&c, &done)[0].detail["chat"], json!({ "session": "s_new", "new": true }));
}

#[tokio::test]
async fn ask_in_an_existing_chat_adds_only_its_message_after_the_chat() {
    let c = chats();
    let done = run_in(&c, request(automation(json!([{ "ask": "What is my name?", "system": "Answer in one word.", "session": "existing" }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    let messages = &asks[0].messages;
    assert_eq!(messages.len(), 3, "the chat's two messages, then the step's");
    assert_eq!(messages[0]["content"], "My name is Asha.");
    assert_eq!(messages[2], json!({ "role": "user", "content": "Answer in one word.\n\nWhat is my name?" }));
    assert_eq!(asks[0].session.as_deref(), Some("s_old"));
}

#[tokio::test]
async fn a_step_keeps_one_exchange_in_its_chat() {
    let c = chats();
    // One request: the chat logs it, nothing more is written
    let done = run_in(&c, request(automation(json!([{ "ask": "Hi", "session": "daily-notes" }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    assert_eq!(c.host.inner.asks.lock().unwrap()[0].turn_start, 2, "system and the step's message");
    assert!(c.host.ended.lock().unwrap().is_empty());
    // Tool rounds: only the first request is at turn_start; the end logs the rounds and the answer
    let call = AskAnswer { tool_calls: vec![json!({ "id": "c1", "type": "function", "function": { "name": "mcp_x_echo", "arguments": "{}" } })], ..Default::default() };
    *c.host.inner.agent_script.lock().unwrap() = vec![call, AskAnswer { text: "all done".into(), ..Default::default() }];
    c.host.inner.asks.lock().unwrap().clear();
    let done = run_in(&c, request(automation(json!([{ "agent": "Echo", "tools": ["mcp:x/echo"], "session": "existing" }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!((asks[0].messages.len(), asks[0].turn_start), (3, 3));
    assert_eq!(asks[1].messages.len(), 5, "the call and its result come after the first request");
    drop(asks);
    let end = c.host.ended.lock().unwrap().remove(0);
    assert_eq!((end.session.as_str(), end.position, end.answer.as_deref()), ("s_old", 3, Some("all done")));
    assert_eq!(end.rounds.iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["assistant", "tool"]);
    // A schema retry in a chat keeps the step's message as it was logged and adds the request after it
    c.host.inner.asks.lock().unwrap().clear();
    *c.host.inner.agent_script.lock().unwrap() = vec![AskAnswer { text: "no json".into(), ..Default::default() }, AskAnswer { text: "{\"ok\": true}".into(), ..Default::default() }];
    let done = run_in(&c, request(automation(json!([{ "ask": "Check", "session": "existing", "output_schema": { "type": "object" } }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks[1].messages[2], asks[0].messages[2], "the logged step message is not rewritten");
    assert_eq!(asks[1].messages.len(), 5);
    drop(asks);
    let end = c.host.ended.lock().unwrap().remove(0);
    assert_eq!((end.position, end.answer.as_deref()), (3, Some("{\"ok\": true}")));
    // A failed step tells the chat, so an empty first answer does not stay
    *c.host.inner.agent_script.lock().unwrap() = vec![AskAnswer { text: "no json".into(), ..Default::default() }];
    let failed = run_in(&c, request(automation(json!([{ "ask": "Check", "session": "existing", "output_schema": { "type": "object" }, "schema_retries": 0 }])), json!({}))).await;
    assert_eq!(failed.error.unwrap().kind, "invalid_output");
    let end = c.host.ended.lock().unwrap().remove(0);
    assert_eq!((end.position, end.answer), (3, None));
}

#[tokio::test]
async fn attachments_are_read_once_for_every_round() {
    let c = chats_reading_parts();
    let call = |id: &str| AskAnswer { tool_calls: vec![json!({ "id": id, "type": "function", "function": { "name": "mcp_x_echo", "arguments": "{}" } })], ..Default::default() };
    *c.host.inner.agent_script.lock().unwrap() = vec![call("a"), call("b"), AskAnswer { text: "seen".into(), ..Default::default() }];
    let done = run_in(&c, request(automation(json!([{ "agent": "Look", "tools": ["mcp:x/echo"], "attachments": ["data:image/png;base64,AA=="] }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    assert_eq!(*c.host.reads.lock().unwrap(), 1);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks.len(), 3);
    for ask in asks.iter() {
        assert_eq!(ask.messages[1]["content"][0]["file_url"]["url"], "data:image/png;base64,AA==");
        assert!(ask.messages[1].get("attachments").is_none());
    }
}

#[tokio::test]
async fn a_chat_needs_write_and_a_dry_run_keeps_none() {
    let c = chats();
    let mut read_only = request(automation(json!([{ "ask": "Hi", "session": "daily-notes" }])), json!({}));
    read_only.permissions["scopes"] = json!(["read"]);
    assert_eq!(run_in(&c, read_only).await.error.unwrap().kind, "permission");
    let mut dry = request(automation(json!([{ "ask": "Hi", "session": "daily-notes" }])), json!({}));
    dry.dry_run = true;
    let done = run_in(&c, dry).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    assert!(c.host.opened.lock().unwrap().is_empty(), "a dry run opens no chat");
    assert!(c.host.inner.asks.lock().unwrap()[0].session.is_none());
    assert_eq!(records(&c, &done)[0].detail["chat"]["dry_run"], json!("not kept: a dry run changes no chat"));
}

#[tokio::test]
async fn attachments_go_with_the_step_message_as_paths_and_data_uris() {
    let c = chats();
    let steps = json!([{ "ask": "What is in these?", "attachments": ["~/Docs/report.pdf", "data:image/png;base64,AA=="] }]);
    let done = run_in(&c, request(automation(steps), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks[0].attachments, ["~/Docs/report.pdf", "data:image/png;base64,AA=="]);
    assert!(asks[0].messages.is_empty(), "without a chat or tools the request keeps its system and user form");
    // An agent sends them as a field of its own user message
    drop(asks);
    let agent = json!([{ "agent": "Look", "tools": ["mcp:x/echo"], "attachments": ["data:text/plain;base64,aGk="] }]);
    let done = run_in(&c, request(automation(agent), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks.last().unwrap().messages[1]["attachments"], json!(["data:text/plain;base64,aGk="]));
    let bad = run_in(&c, request(automation(json!([{ "ask": "x", "attachments": [12] }])), json!({}))).await;
    assert_eq!(bad.error.unwrap().kind, "invalid_input");
}

#[tokio::test]
async fn ask_with_tools_runs_up_to_three_rounds_and_records_the_calls() {
    let c = chats();
    let call = |id: &str| AskAnswer { tool_calls: vec![json!({ "id": id, "type": "function", "function": { "name": "mcp_x_weather", "arguments": "{\"city\":\"Pune\"}" } })], ..Default::default() };
    *c.host.inner.agent_script.lock().unwrap() = vec![call("c1"), AskAnswer { text: "{\"hot\": true}".into(), ..Default::default() }];
    let steps = json!([{ "id": "w", "ask": "Is it hot in Pune?", "tools": ["mcp:x/weather"], "output_schema": { "type": "object", "required": ["hot"] } }]);
    let done = run_in(&c, request(automation(steps), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let record = records(&c, &done).remove(0);
    assert_eq!(record.output, json!({ "hot": true }));
    assert_eq!(record.detail["rounds"][0]["calls"][0]["tool"], "mcp:x/weather");
    assert_eq!(record.input["tools"], json!(["mcp:x/weather"]));
    assert_eq!(c.host.inner.calls_to("weather"), 1);
    assert!(c.host.inner.asks.lock().unwrap()[0].output_schema.is_some(), "the schema goes with the tools");
    // Rounds stop at three; the model is then asked for its answer without tools
    *c.host.inner.agent_script.lock().unwrap() = vec![call("a"), call("b"), call("c"), AskAnswer { text: "sunny".into(), ..Default::default() }];
    c.host.inner.asks.lock().unwrap().clear();
    let done = run_in(&c, request(automation(json!([{ "ask": "Weather?", "tools": ["mcp:x/weather"] }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    assert_eq!(records(&c, &done)[0].detail["rounds"].as_array().unwrap().len(), 3);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks.len(), 4);
    assert!(asks[3].tools.is_empty());
    // A tool outside permissions.tools stops the step before the model is asked
    drop(asks);
    let mut narrow = request(automation(json!([{ "ask": "x", "tools": ["mcp:x/weather"] }])), json!({}));
    narrow.permissions["tools"] = json!(["mcp:x/echo"]);
    assert_eq!(run_in(&c, narrow).await.error.unwrap().kind, "permission");
}

#[tokio::test]
async fn a_providers_fields_on_each_call_go_back_unchanged_in_every_round() {
    // Gemini 3 signs the first of its parallel calls in each round; the next request must carry
    // every earlier call as it came (https://aistudio.google.com/docs/thought-signatures?generate-content=true)
    let c = chats();
    let round = |n: u32| AskAnswer {
        tool_calls: vec![
            json!({ "id": format!("c{n}a"), "type": "function", "extra_content": { "google": { "thought_signature": format!("SIG{n}") } }, "function": { "name": "mcp_x_weather", "arguments": "{\"city\":\"Pune\"}" } }),
            json!({ "id": format!("c{n}b"), "type": "function", "function": { "name": "mcp_x_weather", "arguments": "{\"city\":\"Goa\"}" } }),
        ],
        ..Default::default()
    };
    *c.host.inner.agent_script.lock().unwrap() = vec![round(1), round(2), round(3), AskAnswer { text: "sunny".into(), ..Default::default() }];
    let done = run_in(&c, request(automation(json!([{ "ask": "Weather?", "tools": ["mcp:x/weather"] }])), json!({}))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let asks = c.host.inner.asks.lock().unwrap();
    assert_eq!(asks.len(), 4);
    for (ask, rounds) in asks.iter().zip(0..) {
        let sent: Vec<&Value> = ask.messages.iter().filter(|m| m["role"] == "assistant" && m["tool_calls"].is_array()).collect();
        assert_eq!(sent.len(), rounds, "request {rounds} carries every earlier round");
        for (n, message) in sent.iter().enumerate() {
            assert_eq!(message["tool_calls"], json!(round(n as u32 + 1).tool_calls), "round {} as it came", n + 1);
        }
    }
}

#[tokio::test]
async fn a_dry_run_calls_only_tools_that_change_nothing_in_model_rounds() {
    let c = chats();
    let call = |id: &str, f: &str| AskAnswer { tool_calls: vec![json!({ "id": id, "type": "function", "function": { "name": f, "arguments": "{\"q\":\"x\"}" } })], ..Default::default() };
    for kind in ["ask", "agent"] {
        *c.host.inner.agent_script.lock().unwrap() = vec![call("c1", "mcp_x_weather"), call("c2", "mcp_x_echo"), AskAnswer { text: "done".into(), ..Default::default() }];
        let mut dry = request(automation(json!([{ kind: "Check", "tools": ["mcp:x/weather", "mcp:x/echo"] }])), json!({}));
        dry.dry_run = true;
        let done = run_in(&c, dry).await;
        assert_eq!(done.status, RunStatus::Succeeded, "{kind}: {:?}", done.error);
        assert_eq!(c.host.inner.calls_to("weather"), 0, "{kind}: a tool that may change something is not called");
        let rounds = &records(&c, &done)[0].detail["rounds"];
        assert_eq!(rounds[0]["calls"][0]["dry_run"], json!("not run: it may change something"), "{kind}");
        assert!(rounds[1]["calls"][0].get("dry_run").is_none(), "{kind}: a read-only tool runs");
    }
    assert_eq!(c.host.inner.calls_to("echo"), 2);
}

#[tokio::test]
async fn tool_search_adds_the_found_tools_that_permissions_allow() {
    let c = chats();
    let mut r = request(automation(json!([{ "id": "s", "agent": "Find my notes about rent", "tools": ["mcp:x/echo"], "tool_search": true, "session": "existing" }])), json!({}));
    r.permissions["tools"] = json!(["mcp:x/echo", "plugin:notes/find"]);
    let done = run_in(&c, r).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let record = records(&c, &done).remove(0);
    assert_eq!(record.detail["tool_search"]["found"], json!(["plugin:notes/find"]));
    let left: Vec<&str> = record.detail["tool_search"]["left_out"].as_array().unwrap().iter().map(|l| l["tool"].as_str().unwrap()).collect();
    assert_eq!(left, ["plugin:notes/delete", "mcp:web/send"]);
    assert_eq!(record.input["tools"], json!(["mcp:x/echo", "plugin:notes/find"]));
    let asks = c.host.inner.asks.lock().unwrap();
    let functions: Vec<&str> = asks[0].tools.iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert_eq!(functions, ["mcp_x_echo", "plugin_notes_find"]);
    assert_eq!(asks[0].session.as_deref(), Some("s_old"));
    let discover = c.host.inner.calls.lock().unwrap().iter().find(|(m, _)| m == "tools.discover").cloned().unwrap();
    assert_eq!(discover.1, json!({ "query": "Find my notes about rent" }));
}

#[tokio::test]
async fn a_tool_step_sends_its_settings_with_secrets_read_from_the_environment() {
    let b = bench(TestHost::default());
    std::env::set_var("CLUAIZ_TEST_SHOP_KEY", "k-123");
    let f = json!({ "automation": "cluaiz.automation/1", "name": "test", "secrets": ["CLUAIZ_TEST_SHOP_KEY"], "inputs": { "region": { "type": "string" } },
        "steps": [{ "tool": "mcp:x/echo", "with": { "q": 1 }, "settings": { "API_KEY": "env:CLUAIZ_TEST_SHOP_KEY", "REGION": "${{ inputs.region }}" } }] });
    let done = run_with(&b, request(f, json!({ "region": "eu" }))).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let (_, params) = b.host.calls.lock().unwrap()[0].clone();
    assert_eq!(params["settings"], json!({ "API_KEY": "k-123", "REGION": "eu" }));
    let record = steps_of(&b, &done).remove(0);
    assert!(!record.input.to_string().contains("k-123"), "the secret is not in the record");
    let mut missing = automation(json!([{ "tool": "mcp:x/echo", "settings": { "API_KEY": "env:CLUAIZ_TEST_NOT_SET_ANYWHERE" } }]));
    missing["secrets"] = json!(["CLUAIZ_TEST_NOT_SET_ANYWHERE"]);
    assert_eq!(run(&b, missing).await.error.unwrap().kind, "invalid_input");
    // An input (a webhook body, say) that writes `env:NAME` reads nothing outside `secrets`
    std::env::set_var("CLUAIZ_TEST_OTHER_VALUE", "must-not-leak");
    let calls = b.host.calls.lock().unwrap().len();
    let f = json!({ "automation": "cluaiz.automation/1", "name": "test", "secrets": ["CLUAIZ_TEST_SHOP_KEY"], "inputs": { "k": { "type": "string" } },
        "steps": [{ "tool": "mcp:x/echo", "settings": { "API_KEY": "${{ inputs.k }}" } }] });
    let injected = run_with(&b, request(f, json!({ "k": "env:CLUAIZ_TEST_OTHER_VALUE" }))).await;
    let error = injected.error.unwrap();
    assert_eq!(error.kind, "permission", "{}", error.message);
    assert_eq!(b.host.calls.lock().unwrap().len(), calls, "the tool is not called");
    std::env::remove_var("CLUAIZ_TEST_OTHER_VALUE");
    std::env::remove_var("CLUAIZ_TEST_SHOP_KEY");
}

#[tokio::test]
async fn every_engine_route_is_called_and_reads_nothing_in_a_dry_run_it_may_not() {
    let b = bench(TestHost::default());
    for route in ["embeddings", "speech", "transcription", "ingest"] {
        let done = run(&b, automation(json!([{ "call": route, "with": { "input": "hi" } }]))).await;
        assert_eq!(done.status, RunStatus::Succeeded, "{route}: {:?}", done.error);
        assert_eq!(b.host.calls_to(route), 1, "{route}");
        // Each route changes nothing, so a dry run runs it for real
        let mut dry = request(automation(json!([{ "call": route, "with": {} }])), json!({}));
        dry.dry_run = true;
        assert_eq!(run_with(&b, dry).await.status, RunStatus::Succeeded);
        assert_eq!(b.host.calls_to(route), 2, "{route} in a dry run");
    }
    // Saving one asks for the scope read, the default model and the file's folder
    let f = automation(json!([{ "call": "transcription", "with": { "file": "~/Audio/a.wav" } }]));
    let report = cluaiz_automation::validate::validate(&f, Some("test"), &cluaiz_automation::host::NoCatalog);
    assert_eq!(report.permissions_needed["scopes"], json!(["read"]));
    assert_eq!(report.permissions_needed["models"], json!(["*"]));
    assert_eq!(report.permissions_needed["folders"], json!(["~/Audio/a.wav"]));
}

#[tokio::test]
async fn an_unknown_step_kind_is_an_invalid_input() {
    let b = bench(TestHost::default());
    let done = run(&b, automation(json!([{ "id": "x", "teleport": "home" }]))).await;
    let error = done.error.unwrap();
    assert_ne!(error.kind, "unavailable");
    assert!(!error.message.contains("not built"), "{}", error.message);
}

#[test]
fn the_new_fields_are_offered_and_checked() {
    let f = automation(json!([
        { "ask": "a", "tools": ["mcp:x/echo"], "attachments": ["~/Docs/a.pdf", "https://api.example.com/b.png"], "session": "notes", "allow_untrusted": true },
        { "agent": "b", "tools": ["mcp:x/echo"], "attachments": ["data:image/png;base64,AA=="], "tool_search": true }
    ]));
    let report = cluaiz_automation::validate::validate(&f, Some("test"), &cluaiz_automation::host::NoCatalog);
    assert!(report.valid, "{:?}", report.problems);
    let needed = &report.permissions_needed;
    assert_eq!(needed["folders"], json!(["~/Docs/a.pdf"]));
    assert_eq!(needed["network"], json!(["api.example.com"]));
    assert!(needed["scopes"].as_array().unwrap().contains(&json!("write")), "a chat is written to");
    let schema = cluaiz_automation::format::json_schema::automation_schema();
    let text = schema.to_string();
    for field in ["attachments", "session", "tool_search", "allow_untrusted"] {
        assert!(text.contains(&format!("\"{field}\"")), "{field} is in the JSON Schema");
    }
    let wrong = automation(json!([{ "ask": "a", "session": 5 }]));
    assert!(!cluaiz_automation::validate::validate(&wrong, Some("test"), &cluaiz_automation::host::NoCatalog).valid);
    // Tools found by a search are called with `exec`, as named tools are
    let search = automation(json!([{ "agent": "b", "tools": [], "tool_search": true }]));
    let report = cluaiz_automation::validate::validate(&search, Some("test"), &cluaiz_automation::host::NoCatalog);
    assert!(report.permissions_needed["scopes"].as_array().unwrap().contains(&json!("exec")), "{:?}", report.permissions_needed);
}
