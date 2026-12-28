//! A test in a process of its own with an empty Cluaiz home, and calls through the real router.
use anyhow::{Context, Result};
use axum::{body::Body, http::Request, Router};
use cluaiz_agents::memory::directory::{self, LOCAL_USER};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use tower::ServiceExt;

pub const OWNER: &str = "test_session_token";
pub const CHILD: &str = "CLUAIZ_HOME_CHILD";

/// Runs `test` in a new process, so that the home and the settings are its own
pub fn isolated<F: std::future::Future<Output = Result<()>>>(name: &str, test: impl FnOnce(World) -> F) -> Result<()> {
    if std::env::var(CHILD).as_deref() == Ok(name) {
        return tokio::runtime::Runtime::new()?.block_on(async { test(World::new().await?).await });
    }
    let home = tempfile::tempdir()?;
    let reply = child(name, home.path())?.output()?;
    let text = String::from_utf8_lossy(&reply.stdout);
    text.lines().filter(|line| line.starts_with("::")).for_each(|line| println!("{line}"));
    assert!(reply.status.success(), "{text} {}", String::from_utf8_lossy(&reply.stderr));
    Ok(())
}

pub fn child(name: &str, home: &Path) -> Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args([name, "--exact", "--nocapture", "--include-ignored"]).env("CLUAIZ_HOME", home).env(CHILD, name);
    Ok(command)
}

pub struct World {
    pub router: Router,
    pub home: PathBuf,
}

impl World {
    pub async fn new() -> Result<Self> {
        let home = cluaiz_core::EnvironmentManager::current().global_dir;
        std::fs::create_dir_all(home.join("workspace"))?;
        let state = cluaiz_api::AppState::new_test_state(home.join("workspace"));
        for name in ["ann", "bob"] {
            state.permission_schema.write().await.api_auth.tokens.push(serde_json::from_value(json!({ "name": name, "token": name }))?);
        }
        directory::ensure_user(LOCAL_USER)?;
        Ok(Self { router: cluaiz_api::create_router(state), home })
    }

    /// The Engine started on this home: its settings come from the files, and it has no other key
    pub fn started(home: &Path) -> Self {
        let mut state = cluaiz_api::AppState::new_test_state(home.join("workspace"));
        state.permission_schema = std::sync::Arc::new(tokio::sync::RwLock::new(cluaiz_security::PermissionSchema::load()));
        Self { router: cluaiz_api::create_router(state), home: home.to_path_buf() }
    }

    /// The whole reply of one call of `who`: the owner, or a key by its name
    pub async fn reply(&self, who: &str, method: &str, params: Value) -> Result<Value> {
        let request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json").header("authorization", format!("Bearer {who}"));
        let request = request.body(Body::from(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string()))?;
        let response = self.router.clone().oneshot(request).await?;
        Ok(serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await?)?)
    }

    pub async fn ok(&self, who: &str, method: &str, params: Value) -> Result<Value> {
        let reply = self.reply(who, method, params).await?;
        anyhow::ensure!(reply.get("error").is_none(), "{method}: {reply}");
        Ok(reply["result"].clone())
    }

    /// The error's type
    pub async fn no(&self, who: &str, method: &str, params: Value) -> Result<String> {
        let reply = self.reply(who, method, params).await?;
        anyhow::ensure!(reply.get("result").is_none(), "{method} should fail: {reply}");
        Ok(reply["error"]["data"]["type"].as_str().unwrap_or_default().to_string())
    }

    pub async fn chat(&self, who: &str, project: Option<&str>) -> Result<String> {
        let made = self.ok(who, "sessions.create", json!({ "title": "Chat", "project_id": project })).await?;
        Ok(made["id"].as_str().context("chat id")?.to_string())
    }
}
