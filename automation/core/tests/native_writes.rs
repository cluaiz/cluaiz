//! Runner behaviour, not live database execution.
mod common;
use common::*;
use cluaiz_automation::journal::RunStatus;
use serde_json::json;

#[tokio::test]
async fn native_write_loss_is_not_replayed_by_the_step_or_its_parent() {
    for (name,function) in [("sql-database-write","execute_sql"),("mongodb-write","insert-many")] {
        for parent in [false,true] {
            let b = bench(TestHost::default());
            let step = json!({"id":"mutation","tool":format!("mcp:{name}/{function}"),
                "retry":{"max":3,"delay":"1ms","jitter":false},"with":{}});
            let steps = if parent { json!([{"if":true,"retry":{"max":3,"delay":"1ms"},"then":[step]}]) } else { json!([step]) };
            let done = run(&b,automation(steps)).await;
            assert_eq!(done.status,RunStatus::Failed);
            assert_eq!(done.error.as_ref().map(|error|error.kind.as_str()),Some("network"));
            assert_eq!(b.host.calls_to(function),1,"a lost write response must not trigger another call");
        }
    }
}

#[test]
fn validation_requests_explicit_write_scope_for_both_native_forms() {
    for (name,function) in [("sql-database-write","execute_sql"),("mongodb-write","insert-many")] {
        for step in [json!({"tool":format!("mcp:{name}/{function}"),"with":{}}),
            json!({"call":"tools.call","with":{"kind":"mcp","name":name,"fn":function,"input":{}}})] {
            let report = cluaiz_automation::validate::validate(&automation(json!([step])),None,&TestCatalog);
            let needed = report.needed.to_value();
            assert!(needed["tools"].as_array().expect("tool requirements").contains(&json!(format!("mcp:{name}/{function}"))));
            assert!(needed["scopes"].as_array().expect("scope requirements").contains(&json!("write")));
        }
    }
}
