//! Trusted dispatchers create this call before exact owner approval, then consume it once.
use super::{client, database_guard as guard, manifest::McpManifestParser};
use crate::{plugins::http::connection::Scope, ToolsEngine};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn protected(kind: &str, name: &str) -> bool { kind == "mcp" && guard::is_write(name) }

pub struct Call {
    dir: PathBuf,
    scope: Scope,
    input: Value,
    frozen: Option<client::Frozen>,
    fingerprint: [u8; 32],
    name: String,
    function: String,
}

impl Call {
    pub fn prepare(scope: Scope, name: &str, function: Option<&str>, input: Value) -> Result<Self> {
        ensure!(crate::tool_env::call_values().is_empty(),"Database writes require saved owner settings; per-call overrides are not allowed");
        guard::input(name,function, &input).map_err(anyhow::Error::msg)?;
        let mongo = name == guard::MONGO_ID;
        let entry = ToolsEngine::get_tool(name)?.filter(|entry| entry.enabled && entry.category == "mcp")
            .ok_or_else(|| anyhow::anyhow!("Enable the approved database write connector"))?;
        let dir = ToolsEngine::resolve_component_dir("mcp", name)
            .ok_or_else(|| anyhow::anyhow!("Missing database write connector"))?.canonicalize()?;
        ensure!(dir == PathBuf::from(entry.local_dir).canonicalize()?, "database connector location changed");
        let raw = std::fs::read(dir.join("package.json"))?;
        let value: Value = serde_json::from_slice(&raw)?;
        let exposed = if mongo { json!({"insert-many":["connectionId","database","collection","documents"]}) } else { json!({"execute_sql":["sql"]}) };
        ensure!(value["id"] == name && value["expose"] == exposed, "Invalid database write manifest");
        let manifest = McpManifestParser::parse_str(std::str::from_utf8(&raw)?)
            .ok_or_else(|| anyhow::anyhow!("Invalid database write manifest"))?;
        let execution = manifest.execution.as_ref().ok_or_else(|| anyhow::anyhow!("Missing database execution"))?;
        ensure!(execution.url.is_none() && execution.command == if mongo {"npx"} else {"node"}, "Database writes require the stdio connector");
        let config = cluaiz_core::EnvironmentManager::current().config_dir();
        ensure!(crate::permissions::effective(&config,"mcp",name,&value).iter()
            .any(|permission|permission.kind == "network" && permission.on), "Enable database connector network permission");
        let mut env = execution.env.clone();
        env.extend(crate::tool_env::values(name, &value, &config));
        ensure!(guard::project(env.get("CLUAIZ_DATABASE_PROJECT").map(String::as_str),scope.project_id()),
            "This database write connection is not granted to the active project");
        let setting = if mongo {"MDB_MCP_CONNECTION_STRING"} else {"CLUAIZ_SQL_WRITE_DSN"};
        ensure!(env.get(setting).is_some_and(|value|!value.is_empty()), "Save a dedicated database write connection");
        let workspace = scope.work_dir().to_path_buf();
        let fingerprint = guard::fingerprint(&raw,&env,&workspace)?;
        Ok(Self { dir, scope, input, frozen:Some(client::Frozen { manifest, env, workspace }), fingerprint,
            name:name.into(),function:function.unwrap_or_default().into() })
    }

    /// Configuration digest binds the saved destination without exposing the credential.
    pub fn binding(&self) -> Value {
        json!({"project":self.scope.project_id(),"tool":self.name,"fn":self.function,
            "input":self.input,"configuration":self.fingerprint})
    }

    pub fn display(&self) -> Value { json!({"project":self.scope.project_id(),"tool":self.name,"fn":self.function,"input":self.input}) }

    fn recheck(&self) -> Result<()> {
        let scope = self.scope.refreshed()?;
        let current = Self::prepare(scope,&self.name,Some(&self.function),self.input.clone())?;
        ensure!(current.dir == self.dir && current.fingerprint == self.fingerprint, "database configuration changed; request a fresh approval");
        Ok(())
    }

    pub async fn execute(self) -> Result<Value> { self.execute_rechecked(||Ok(())).await }

    pub async fn execute_rechecked(mut self, recheck: impl FnOnce() -> Result<()> + Send) -> Result<Value> {
        self.recheck()?;
        let frozen = self.frozen.take().ok_or_else(||anyhow::anyhow!("Database snapshot already spent"))?;
        let dir = self.dir.clone();
        let function = self.function.clone();
        let input = self.input.clone();
        // A fresh private process receives the exact snapshot. Never reuse a server's old credentials.
        client::call_database(&dir,frozen,function,input,move || { self.recheck()?; recheck() }).await
            .map_err(|_|anyhow::anyhow!("Database call failed or its result was withheld; inspect database state before retrying"))
    }
}
