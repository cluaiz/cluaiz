use super::job_tools::*;
use serde_json::{json, Value};

fn names(allowed: impl Fn(&str) -> bool) -> Vec<String> {
    schemas(allowed, None).iter().map(|s| s["function"]["name"].as_str().unwrap().to_owned()).collect()
}
#[test]
fn a_function_is_offered_only_with_its_methods() {
    assert_eq!(names(|_| true), [DRAFT, SAVE, AGENT]);
    assert_eq!(names(|m| m.starts_with("agents.")), [AGENT]);
    assert_eq!(names(|m| m != "automations.save" && m != "agents.set"), [DRAFT]);
    assert!(names(|_| false).is_empty());
}
#[test]
fn only_saving_asks_and_a_strict_chat_asks_for_an_agent_too() {
    for (mode, save, agent) in [("full_access", false, false), ("sandboxed", true, false), ("strict", true, true)] {
        assert_eq!((asks(SAVE, mode).is_some(), asks(AGENT, mode).is_some()), (save, agent), "{mode}");
        assert_eq!(asks(DRAFT, mode), None);
    }
    assert!(asks(SAVE, "unknown").is_some());
}
#[test]
fn the_model_cannot_name_a_project_or_a_chat() {
    for field in ["project", "session_id", "overwrite", "enable"] {
        let mut given = json!({"draft": "x"});
        given[field] = json!("other");
        let error = arguments::<Save>(SAVE, given).unwrap_err();
        assert!(error.contains(field) && error.contains("\"done\":false"), "{error}");
    }
    assert!(arguments::<Agent>(AGENT, json!({"name":"a"})).is_err());
    for more in ["flow", "permissions"] {
        assert!(arguments::<Save>(SAVE, json!({"draft":"x", more:{}})).is_err(), "only the id says what is saved");
    }
}
#[test]
fn an_automation_is_an_object_and_a_text_is_still_read() {
    let object = json!({"name":"a","steps":[{"id":"w","call":"fs.write","with":{"text":"say \"hi\"\nnow: # yes"}}]});
    let draft = arguments::<Draft>(DRAFT, json!({"flow": object})).unwrap();
    let text = text_of(&draft.flow.unwrap());
    assert!(text.starts_with("name: a\nsteps:"), "{text}");
    assert_eq!(serde_yaml::from_str::<Value>(&text).unwrap(), object);
    let draft = arguments::<Draft>(DRAFT, json!({"flow": "```yaml\nname: a\n```"})).unwrap();
    assert_eq!(text_of(&draft.flow.unwrap()), "name: a");
    let form = json!({"type":"object","properties":{"name":{"type":"string"}}});
    for (given, shown) in [(Some(form.clone()), form), (None, json!("object"))] {
        let all = schemas(|_| true, given.clone());
        let flow = &all[0]["function"]["parameters"]["properties"]["flow"];
        assert!(*flow == shown || flow["type"].to_string().contains("object"), "{flow}");
        assert_eq!(flow["properties"].is_object(), given.is_some());
    }
}
#[test]
fn a_failed_read_shows_its_place_and_an_example_for_it() {
    let text = r#"{"steps":[{"with":{"text":"say "hi" now"}}]}"#;
    let error = serde_json::from_str::<Value>(text).unwrap_err().to_string();
    assert!(near(text, &error).unwrap().contains("say \"h"), "{error}");
    assert_eq!((near(text, "no field `x`"), near("", "line 1 column 9"), near("अब", "line 1 column 99").as_deref()), (None, None, Some("अब")));
    assert!(example("/on/0/schedule")["on"].is_array() && example("/name")["name"].is_string());
    assert_eq!(example("/steps/0/cal")["steps"][0]["call"], "fs.write");
}
#[test]
fn permissions_are_the_same_in_any_order_and_never_when_one_is_left_out() {
    let needed = json!({"methods":["fs.read","fs.write"],"scopes":["write"]});
    assert!(same_permissions(&json!({"scopes":["write"],"methods":["fs.write","fs.read"],"tools":[],"outside_content":false}), &needed));
    for other in [json!({}), json!({"methods":["fs.read"],"scopes":["write"]}), json!({"methods":["fs.read","fs.write"],"scopes":["write"],"tools":["*"]})] {
        assert!(!same_permissions(&other, &needed), "{other}");
    }
    assert!(same_permissions(&Value::Null, &json!({})));
}
#[test]
fn problems_name_the_place_and_warnings_are_left_out() {
    let report = json!({"problems":[
        {"severity":"error","code":"unknown_field","path":"/steps/0","message":"no field `cal`","fix":"call","line":4},
        {"severity":"warning","path":"/steps/1","message":"add retry"}]});
    assert_eq!(problems(&report), [json!({"path":"/steps/0","problem":"no field `cal`","use":"call","line":4})]);
}
#[test]
fn a_fence_around_the_text_is_dropped() {
    assert_eq!(unfenced("```yaml\nname: a\n```"), "name: a");
    assert_eq!(unfenced(" name: a\n"), "name: a");
    assert_eq!((format("{\"a\":1}"), format("name: a")), ("json", "yaml"));
}
