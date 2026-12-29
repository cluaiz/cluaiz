//! `workspace.index` and `workspace.item` with a project's sources, through the real CEP dispatcher
//! and the production methods. One test per binary: it sets its own CLUAIZ_HOME.

#[path = "isolated_home.rs"]
mod isolated_home;
#[path = "../../../api/src/cep/roots.rs"]
pub mod roots;
#[path = "../../../api/src/cep/methods/workspace.rs"]
mod workspace;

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
use std::{path::Path, sync::Arc, time::Duration};

fn save(folder: &Path, kind: &str, name: &str, detail: Value) -> Result<()> {
    std::fs::create_dir_all(folder.join("pages"))?;
    let mut record = json!({ "format": "cluaiz.source/1", "kind": kind, "name": name, "note": "Refund\nrules", "created": "" });
    record[kind] = detail;
    std::fs::write(folder.join("pages/refund.md"), "---\nurl: https://acme.com/refund\ncopied: 2026-12-23T10:00:00Z\n---\n30 days.")?;
    Ok(std::fs::write(folder.join("source.json"), record.to_string())?)
}

#[tokio::test]
async fn sources_are_listed_and_read_for_the_owner_and_hidden_from_a_key() -> Result<()> {
    let home = isolated_home::IsolatedHome::new()?;
    let outside = tempfile::tempdir()?;
    let (alpha, _) = Projects::shared().link("u_owner", outside.path(), Some("Alpha"), None)?;
    let beta = Projects::shared().create("u_owner", "Beta", None)?;
    let page = json!({ "url": "https://acme.com/refund", "title": "Refunds", "file": "refund.md" });
    save(&alpha.folder.join("sources/websites/help"), "website", "Help", json!({ "start": "https://acme.com", "pages": [page] }))?;
    save(&beta.folder.join("sources/apis/shop"), "api", "Shop", json!({ "base": "https://api.shop.com", "sign_in": "none", "methods": ["GET"], "endpoints": [] }))?;

    let ctx = cep::CallCtx { state: Arc::new(cep::WorkspaceState { current_workspace_dir: Arc::new(tokio::sync::RwLock::new(outside.path().to_path_buf())) }) };
    let mut registry = Registry::new();
    workspace::register(&mut registry);
    let engine = Engine::new(registry, ApprovalStore::new(Duration::from_secs(60)), TaskStore::new(8, 60_000, 60_000), Limits::default(), "Sources contract", "test");
    let call = async |principal: &Principal, method: &str, params: Value| -> Result<Value> {
        let request = serde_json::to_vec(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))?;
        Ok(serde_json::from_slice(&engine.call(ctx.clone(), Arc::new(principal.clone()), &request).await.context("reply")?)?)
    };
    let owner = Principal::owner();
    let index = call(&owner, "workspace.index", json!({})).await?;
    let sources = index["result"]["sources"].as_array().context("sources")?;
    assert_eq!(sources.len(), 1, "{index}");
    let expected = json!({ "kind": "website", "name": "Help", "description": "Refund rules", "url": "https://acme.com", "pages": 1, "found_in": "sources/websites", "path": sources[0]["path"] });
    assert_eq!(sources[0], expected);
    assert!(sources[0]["path"].as_str().is_some_and(|path| !path.starts_with(r"\\?\") && path.ends_with("source.json")));
    assert_eq!(index["result"]["skills"], json!([]));

    let read = call(&owner, "workspace.item", json!({ "name": "Help/refund" })).await?;
    let text = read["result"]["text"].as_str().context("text")?;
    assert!(text.starts_with("Copy of the web page https://acme.com/refund") && text.ends_with("30 days."), "{read}");
    assert_eq!((&read["result"]["kind"], &read["result"]["name"]), (&json!("website"), &json!("Help/refund")));
    // The other project's API is not here, in no spelling; in its own folder it is
    for name in ["Shop", "Help/../../../../beta/sources/apis/shop/source.json"] {
        assert_eq!(call(&owner, "workspace.item", json!({ "name": name })).await?["error"]["code"], -32004, "{name}");
    }
    let shop = call(&owner, "workspace.item", json!({ "name": "shop", "kind": "api", "path": beta.work_dir })).await?;
    assert!(shop["result"]["text"].as_str().is_some_and(|text| text.contains("http_request")), "{shop}");
    assert_eq!(call(&owner, "workspace.item", json!({ "name": "shop", "kind": "page" })).await?["error"]["code"], -32602);

    // A key is its own user: it learns nothing of the sources
    let key = Principal { groups: None, id: "token:ci".into(), user: "u_token_ci".into(), scopes: vec![Scope::Read], roots: None, on_denied: OnDenied::Error, owner: false };
    let seen = call(&key, "workspace.index", json!({})).await?;
    assert_eq!(seen["result"]["sources"], json!([]), "{seen}");
    let refused = call(&key, "workspace.item", json!({ "name": "Help/refund" })).await?;
    assert!(refused["error"]["code"] == -32004 && !refused.to_string().contains("acme"), "{refused}");
    // An owner's client limited to the linked folder does not reach into the Cluaiz home
    let limited = Principal { roots: Some(vec![outside.path().canonicalize()?]), ..Principal::owner() };
    assert_eq!(call(&limited, "workspace.index", json!({})).await?["result"]["sources"], json!([]));
    drop(home);
    Ok(())
}
