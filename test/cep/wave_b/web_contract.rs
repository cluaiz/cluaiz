//! `web.*` through the real CEP dispatcher and the production methods, without a request to the
//! internet. One test per binary: it sets its own CLUAIZ_HOME.

#[path = "isolated_home.rs"]
mod isolated_home;
#[path = "../../../api/src/cep/roots.rs"]
pub mod roots;
#[path = "../../../api/src/cep/methods/web.rs"]
mod web;

mod cep {
    pub use crate::roots;
    use std::{path::PathBuf, sync::Arc};

    pub struct WorkspaceState {
        pub current_workspace_dir: Arc<tokio::sync::RwLock<PathBuf>>,
    }

    #[derive(Clone)]
    pub struct CallCtx {
        pub state: Arc<WorkspaceState>,
    }
}

use anyhow::{Context, Result};
use cluaiz_agents::workspace::projects::Projects;
use cluaiz_cep::{ApprovalStore, Engine, Limits, OnDenied, Principal, Registry, Scope, TaskStore};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn websites_are_read_without_a_plugin_for_the_owner_and_not_for_a_key() -> Result<()> {
    let home = isolated_home::IsolatedHome::new()?;
    let project = Projects::shared().create("u_owner", "Alpha", None)?;
    let ctx = cep::CallCtx { state: Arc::new(cep::WorkspaceState { current_workspace_dir: Arc::new(tokio::sync::RwLock::new(project.work_dir.clone())) }) };
    let mut registry = Registry::new();
    web::register(&mut registry);
    let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(8, 60_000, 60_000), Limits::default(), "Web contract", "test");
    let call = async |principal: &Principal, method: &str, params: Value| -> Result<Value> {
        let request = serde_json::to_vec(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))?;
        Ok(serde_json::from_slice(&engine.call(ctx.clone(), Arc::new(principal.clone()), &request).await.context("reply")?)?)
    };
    let owner = Principal::owner();
    let key = Principal { groups: None, id: "token:ci".into(), user: "u_token_ci".into(), scopes: vec![Scope::Read, Scope::Exec], roots: None, on_denied: OnDenied::Error, owner: false };
    for method in ["web.crawl", "web.read"] {
        // The network checks answer: no plugin is asked for, and a private address is not reached
        let private = call(&owner, method, json!({ "url": "https://127.0.0.1/" })).await?;
        assert_eq!(private["result"]["status"], "error", "{private}");
        assert!(private["result"]["message"].as_str().is_some_and(|text| text.contains("private address")), "{private}");
        for wrong in [json!({ "url": "ftp://acme.com" }), json!({ "url": "https://acme.com", "max_chars": 0 }), json!({ "url": "https://acme.com", "plugin": "x" }), json!({ "url": "https://acme.com", "path": "nowhere" })] {
            assert!(call(&owner, method, wrong.clone()).await?["error"]["code"].is_i64(), "{wrong}");
        }
        assert_eq!(call(&key, method, json!({ "url": "https://127.0.0.1/" })).await?["error"]["code"], -32002);
        let reader = Principal { scopes: vec![Scope::Read], ..Principal::owner() };
        assert_eq!(call(&reader, method, json!({ "url": "https://127.0.0.1/" })).await?["error"]["code"], -32002);
    }

    // An API: a read is sent, a write or a call with a key asks first, and the key is never shown
    let blocked = call(&owner, "web.request", json!({ "url": "https://127.0.0.1/orders" })).await?;
    assert_eq!((&blocked["result"]["status"], &blocked["result"]["code"]), (&json!("error"), &json!("blocked")), "{blocked}");
    let asked = call(&owner, "web.request", json!({ "url": "https://127.0.0.1/orders", "method": "DELETE" })).await?;
    assert_eq!(asked["error"]["code"], -32003, "{asked}");
    assert_eq!(call(&key, "web.request", json!({ "url": "https://127.0.0.1/" })).await?["error"]["code"], -32002);
    let saved = call(&owner, "web.connect", json!({ "name": "shop", "origin": "https://127.0.0.1", "kind": "bearer", "methods": ["GET"], "secret": "fixture-only-1234" })).await?;
    let reference = format!("connection:{}:shop", project.project.id);
    assert_eq!(saved["result"], json!({ "connection": reference }), "{saved}");
    let listed = call(&owner, "web.connections", json!({})).await?;
    assert_eq!(listed["result"], json!({ "project_id": project.project.id, "connections": [reference] }), "{listed}");
    let mut with_key = json!({ "url": "https://127.0.0.1/orders", "connection": reference });
    for asks in [with_key.clone(), json!({ "url": "https://127.0.0.1/orders", "method": "PUT", "json": {} })] {
        let asked = call(&owner, "web.request", asks).await?;
        assert_eq!(asked["error"]["code"], -32003, "{asked}");
        assert!(!asked.to_string().contains("fixture-only"));
    }
    let asked = call(&owner, "web.request", with_key.clone()).await?;
    let approval = asked["error"]["data"]["approval_id"].as_str().context("approval id")?;
    engine.shared().approvals.decide(approval, true, None).map_err(|error| anyhow::anyhow!("{error:?}"))?;
    with_key["_meta"] = json!({ "approval": approval });
    let sent = call(&owner, "web.request", with_key.clone()).await?;
    assert_eq!(sent["result"]["code"], "blocked", "{sent}");
    assert_eq!(call(&owner, "web.request", with_key).await?["error"]["code"], -32003, "an approval is for one call");
    // Another address or method than the key's own is refused before anyone is asked
    for other in [json!({ "url": "https://127.0.0.2/", "connection": reference }), json!({ "url": "https://127.0.0.1/", "method": "POST", "connection": reference })] {
        assert_eq!(call(&owner, "web.request", other).await?["error"]["code"], -32602);
    }
    for (method, params) in [("web.request", json!({ "url": "https://127.0.0.1/", "connection": reference })), ("web.connections", json!({})), ("web.disconnect", json!({ "name": "shop" }))] {
        assert_eq!(call(&key, method, params).await?["error"]["code"], -32002, "{method}");
    }
    // Another project by its `path`, while this one stays open; each has its own keys
    let beta = Projects::shared().create("u_owner", "Beta", None)?;
    let definition = json!({ "name": "maps", "origin": "https://127.0.0.1", "kind": "api_key", "methods": ["GET"], "secret": "fixture-only-5678", "path": beta.work_dir });
    let maps = call(&owner, "web.connect", definition).await?["result"]["connection"].clone();
    assert_eq!(maps, format!("connection:{}:maps", beta.project.id));
    let elsewhere = json!({ "url": "https://127.0.0.1/", "connection": maps, "path": beta.work_dir });
    assert_eq!(call(&owner, "web.request", elsewhere).await?["error"]["code"], -32003);
    assert_eq!(call(&owner, "web.request", json!({ "url": "https://127.0.0.1/", "connection": maps })).await?["error"]["code"], -32602);
    assert_eq!(call(&owner, "web.connections", json!({})).await?["result"]["connections"], json!([reference]));
    call(&owner, "web.disconnect", json!({ "name": "shop" })).await?;
    assert_eq!(call(&owner, "web.connections", json!({})).await?["result"]["connections"], json!([]));
    drop(home);
    Ok(())
}
