mod common;
use common::*;
use cluaiz_automation::journal::RunStatus;
use serde_json::json;

#[tokio::test]
async fn nested_destination_and_ancestry_reach_the_host_without_changing_inputs() {
    let b = bench(TestHost::default());
    let mut request = request(automation(json!([
        {"run":"same-name","project":"destination","with":{"n":7}}
    ])), json!({}));
    request.permissions["projects"] = json!(["destination"]);
    let done = run_with(&b, request).await;
    assert_eq!(done.status, RunStatus::Succeeded, "{:?}", done.error);
    let calls = b.host.automations_run.lock().unwrap();
    assert_eq!(calls[0].project.as_deref(), Some("destination"));
    assert_eq!(calls[0].inputs, json!({"n":7}));
    assert_eq!(calls[0].parent["ancestors"][0]["automation"], "test");
}

#[tokio::test]
async fn default_destination_stays_implicit_and_invalid_destination_never_calls_host() {
    let b = bench(TestHost::default());
    let done = run(&b, automation(json!([{"run":"child"}]))).await;
    assert_eq!(done.status, RunStatus::Succeeded);
    assert!(b.host.automations_run.lock().unwrap()[0].project.is_none());
    for value in [json!(42), json!(""), json!([])] {
        let done = run(&b, automation(json!([{"run":"child","project":value}]))).await;
        assert_ne!(done.status, RunStatus::Succeeded);
    }
    assert_eq!(b.host.automations_run.lock().unwrap().len(), 1);
}

#[test]
fn project_grants_are_exact_and_survive_confirmation_merges() {
    use cluaiz_automation::permissions;
    let wanted = json!({"projects":["destination"],"run_from":["source"]});
    assert!(permissions::covers(&wanted, &wanted));
    assert!(!permissions::covers(&json!({"projects":["*"],"run_from":["*"]}), &wanted));
    assert_eq!(permissions::merge(&wanted, &json!({})), wanted);
    let mut needed = permissions::Needed::default();
    needed.project("destination");
    assert!(needed.missing(&json!({})).is_some());
    assert!(needed.missing(&json!({"projects":["destination"]})).is_none());
}
