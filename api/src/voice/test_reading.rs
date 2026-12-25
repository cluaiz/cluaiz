use super::reading::*;
use serde_json::{json, Value};
fn delta(delta: Value) -> Value {
    json!({"choices":[{"index":0,"delta":delta}]})
}
fn call(name: &str, sub: Value, arguments: &str) -> Value {
    delta(json!({"tool_calls":[{"type":"plugin","function":{"name":name,"sub_function":sub,"arguments":arguments}}]}))
}
#[test]
fn the_result_is_what_stands_after_the_last_step() {
    let mut r = Reading::default();
    assert_eq!(r.read(&delta(json!({"content":"I look. "}))), Seen::Wrote("I look. ".into()));
    let step = r.read(&call("filesystem", json!("read_file"), r#"{"path":"notes.txt","lines":3}"#));
    assert_eq!(step, Seen::Step { tool: "filesystem".into(), text: "read_file notes.txt".into() });
    assert_eq!(r.read(&delta(json!({"tool_status":{"status":"pending"}}))), Seen::Nothing);
    assert_eq!(r.read(&delta(json!({"tool_status":{"status":"running"}}))), Seen::Runs);
    let over = r.read(&delta(json!({"tool_result":{"status":"completed","result":"x"}})));
    assert_eq!(over, Seen::Over { status: "completed", why: None });
    r.read(&delta(json!({"content":"Rice is cheaper."})));
    r.read(&json!({"choices":[{"delta":{},"finish_reason":"stop"}]}));
    r.read(&json!({"choices":[],"usage":{}}));
    assert_eq!(r.end().unwrap(), "Rice is cheaper.");
}
#[test]
fn a_question_and_its_refusal_are_seen() {
    let mut r = Reading::default();
    let ask = json!({"request_id":"a_1","tool_name":"terminal"});
    assert_eq!(r.read(&delta(json!({"permission_request":ask}))), Seen::Asks(ask));
    let no = r.read(&delta(json!({"tool_result":{"status":"denied","output_result":{"message":"Not now"}}})));
    assert_eq!(no, Seen::Over { status: "denied", why: Some("Not now".into()) });
}
#[test]
fn a_job_that_failed_or_wrote_nothing_has_no_result() {
    let mut r = Reading::default();
    r.read(&delta(json!({"content":"Half"})));
    r.read(&json!({"error":{"message":"C:/private","type":"provider_error","code":null}}));
    let error = r.end().unwrap_err();
    assert_eq!((error.kind(), error.message.contains("private")), (Some("provider_error"), false));
    assert_eq!(Reading::default().end().unwrap_err().kind(), Some("empty_answer"));
    // Only words before the step: they are all there is
    let mut r = Reading::default();
    r.read(&delta(json!({"content":"Saved it."})));
    r.read(&call("fs", Value::Null, "{}"));
    assert_eq!(r.end().unwrap(), "Saved it.");
    let mut r = Reading::default();
    r.read(&delta(json!({"content":"One and"})));
    r.read(&json!({"choices":[{"delta":{},"finish_reason":"length"}]}));
    assert!(r.end().unwrap().contains("limit"));
}
#[test]
fn a_job_has_begun_when_its_model_writes() {
    let delta = |delta: Value| super::reading::begun(&json!({"choices":[{"delta":delta}]}));
    assert!(!delta(json!({"role":"assistant","content":""})) && !delta(json!({})));
    assert!(delta(json!({"content":"I"})) && delta(json!({"reasoning_content":"Hm"})));
    assert!(delta(json!({"tool_calls":[{"function":{"name":"x"}}]})));
}
