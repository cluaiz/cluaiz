//! 🤖 Cluaiz Agents Subsystem (`agents/`)
//! Contains MCP client, plugins runner, skills router, and execution sandboxes.

pub mod execution;
pub mod installer;
pub mod job;
pub mod lifecycle;
pub mod mcp;
pub mod permissions;
pub mod tool_env;
pub mod memory;
pub mod plugins;
pub mod prompt_compiler;
pub mod registry;
pub mod skills;
pub mod telemetry;
pub mod tool_search;
pub mod turn;
pub mod web;
pub mod workspace;

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};
use anyhow::Result;
use serde_json::Value;

/// Folder the App currently has open; set by the API whenever the workspace changes.
static WORKSPACE_DIR: LazyLock<RwLock<Option<PathBuf>>> = LazyLock::new(|| RwLock::new(None));

/// The project a request works in (a chat that names its project): its folders for this request
/// only, so two chats in two projects at the same time never see each other's folder
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectDirs {
    pub id: String,
    /// Where tools run and files are: the project folder, or the folder a linked project points at
    pub work: PathBuf,
    /// A linked project's own folder in the workspace (its `.agents/`), when it is not `work`
    pub agents_home: Option<PathBuf>,
    /// The teams of an organisation the chat is for, whose agent files it reads too
    pub teams: Vec<String>,
}

tokio::task_local! {
    static PROJECT: std::sync::Arc<ProjectDirs>;
}

/// A stream polled inside a project's scope (an answer streamed after the handler returned)
pub struct InProject<S> {
    project: Option<std::sync::Arc<ProjectDirs>>,
    inner: std::pin::Pin<Box<S>>,
}

impl<S> InProject<S> {
    /// Keeps the project of the current scope (none outside one)
    pub fn current(inner: S) -> Self {
        Self { project: ToolsEngine::current_project(), inner: Box::pin(inner) }
    }
}

impl<S: futures::Stream> futures::Stream for InProject<S> {
    type Item = S::Item;
    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<S::Item>> {
        let this = &mut *self;
        match this.project.clone() {
            Some(project) => PROJECT.sync_scope(project, || this.inner.as_mut().poll_next(cx)),
            None => this.inner.as_mut().poll_next(cx),
        }
    }
}

pub use execution::{CancelHandle, DeclarativeScriptRunner, EnvironmentResolver, ExecutionManifest, ExecutionPolicy, PolicyDecision, SandboxTerminalRunner, TerminalRunResult};
pub use installer::{parse_header, AddedHttpMcp, Approved, InstallPlan, EnvironmentStatus, RuntimeEnvironmentManager, RuntimeType, ToolsInstaller, ToolHubInstaller};
pub use lifecycle::{turn_key, ChatLedger, RecordedStep, SessionToolBinding, SessionToolManager, TurnLifecycleEngine, TurnRecord};
pub use mcp::{McpClient, McpManifest};
pub use plugins::{PluginExecutor, PluginManifest};
pub use prompt_compiler::{CompiledPromptTools, ResolvedToolTarget, ToolPromptCompiler};
pub use registry::{ExecutionMode, LoadStrategy, SecurityMode, ToolCategory, ToolEntry, ToolsRegistry};
pub use skills::{ParsedSkill, SkillInstructions, SkillParser};
pub use telemetry::{ContextBreakdown, ContextTracker, SystemContextTelemetry};
pub use tool_search::{Candidate, CatalogEntry, Level as ToolLevel, LoadResult, ToolSearch, FIND_TOOLS_NAME, LOAD_TOOL_NAME, READ_TOOL_FILE_NAME, TOOL_SEARCH_NAME, UNLOAD_TOOL_NAME};

pub use crate as tools;

/// Unified Public Facade: ToolsEngine
/// Single Domain Sovereign Entrypoint for all Tools, Skills, Plugins, and MCP bridges
pub struct ToolsEngine;

impl ToolsEngine {
    /// Records the open workspace. Tools run there: MCP servers start in it and receive it
    /// as their root, and scripts / terminal commands use it as their working directory.
    pub fn set_workspace_dir(dir: PathBuf) {
        memory::prompt_overrides::register();
        // A canonical Windows path (`\\?\C:\...`) breaks programs started in it, such as Node
        let dir = match dir.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(rest) if !rest.starts_with(r"UNC\") => PathBuf::from(rest),
            _ => dir,
        };
        if let Ok(mut current) = WORKSPACE_DIR.write() {
            *current = Some(dir);
        }
    }

    /// The project of the current request, when it names one
    pub fn current_project() -> Option<std::sync::Arc<ProjectDirs>> {
        PROJECT.try_with(|p| p.clone()).ok()
    }

    /// Runs `future` in a project: `workspace_dir` is the project's folder inside it
    pub async fn in_project<F: std::future::Future>(project: Option<std::sync::Arc<ProjectDirs>>, future: F) -> F::Output {
        match project {
            Some(project) => PROJECT.scope(project, future).await,
            None => future.await,
        }
    }

    /// The request's project folder, else the open workspace, else the process working directory.
    pub fn workspace_dir() -> PathBuf {
        if let Ok(dir) = PROJECT.try_with(|p| p.work.clone()) {
            return dir;
        }
        WORKSPACE_DIR
            .read()
            .ok()
            .and_then(|dir| dir.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Loads master tools registry from `~/.cluaiz/config/tools_registry.json`
    pub fn registry() -> Result<ToolsRegistry> {
        memory::prompt_overrides::register();
        ToolsRegistry::load()
    }

    /// Returns all registered tools across all categories
    pub fn list_all_tools() -> Result<Vec<ToolEntry>> {
        let reg = Self::registry()?;
        Ok(reg.list_tools())
    }

    /// Retrieves a specific tool by ID
    pub fn get_tool(id: &str) -> Result<Option<ToolEntry>> {
        let reg = Self::registry()?;
        Ok(reg.get_tool(id).cloned())
    }

    /// Enables or disables a tool
    pub fn set_tool_enabled(id: &str, enabled: bool) -> Result<()> {
        let mut reg = Self::registry()?;
        reg.set_tool_enabled(id, enabled)
    }

    /// Configures execution mode (Auto / Manual)
    pub fn set_tool_execution_mode(id: &str, mode: ExecutionMode) -> Result<()> {
        let mut reg = Self::registry()?;
        reg.set_tool_execution_mode(id, mode)
    }

    /// Configures default turn lifetime
    pub fn set_tool_default_turns(id: &str, turns: i32) -> Result<()> {
        let mut reg = Self::registry()?;
        reg.set_tool_default_turns(id, turns)
    }

    /// Configures security mode (inherit / require_approval / always_allow)
    pub fn set_tool_security_mode(id: &str, mode: SecurityMode) -> Result<()> {
        let mut reg = Self::registry()?;
        reg.set_tool_security_mode(id, mode)
    }

    pub fn set_tool_trust_annotations(id: &str, trust: bool) -> Result<()> {
        let mut reg = Self::registry()?;
        reg.set_tool_trust_annotations(id, trust)
    }

    /// Downloads and installs a tool into `~/.cluaiz/tools/{skills,plugins,mcp}`
    pub async fn install_tool(category: &str, tool_id: &str) -> Result<()> {
        ToolsInstaller::install_component(category, tool_id).await
    }

    /// Removes an installed tool from filesystem and syncs registry
    pub async fn remove_tool(category: &str, tool_id: &str) -> Result<()> {
        ToolsInstaller::remove_component(category, tool_id, None).await.map(|_| ())
    }

    /// Returns active tools bound to a specific chat session
    pub fn get_session_tools(session_id: &str) -> Vec<SessionToolBinding> {
        SessionToolManager::get_session_tools(session_id)
    }

    /// Returns active tool IDs for a session
    pub fn get_active_tool_ids_for_session(session_id: &str) -> Vec<String> {
        SessionToolManager::get_active_tool_ids(session_id)
    }

    /// Updates session tool bindings
    pub fn update_session_tools(session_id: &str, tools: Vec<SessionToolBinding>, detach: Vec<String>) -> Vec<SessionToolBinding> {
        SessionToolManager::update_session_tools(session_id, tools, detach)
    }

    /// Decrements turns upon chat response completion and purges expired tools
    pub fn decrement_session_turns(session_id: &str) {
        TurnLifecycleEngine::decrement_turns(session_id);
    }

    /// Computes real-time context token breakdown and KV-cache telemetry
    pub fn compute_telemetry(active_model_id: &str, session_id: &str, active_tool_ids: &[String], prompt_len: usize, history_len: usize, system_prompt_len: usize, generated_tokens: usize) -> SystemContextTelemetry {
        ContextTracker::compute_telemetry(active_model_id, session_id, active_tool_ids, prompt_len, history_len, system_prompt_len, generated_tokens)
    }

    /// Retrieves instructions for a skill to inject into LLM system prompt
    pub fn get_skill_instructions(skill_id: &str) -> Option<String> {
        SkillInstructions::shared().get(skill_id).map(|s| s.to_string())
    }

    /// Runs a plugin (a normal child process, no sandbox) by path
    pub fn execute_plugin(plugin_dir: &Path, payload: &[u8]) -> Result<Vec<u8>> {
        PluginExecutor::execute(plugin_dir, payload)
    }

    /// Runs a plugin (a normal child process, no sandbox) by name, from ~/.cluaiz/tools/plugins
    pub fn execute_plugin_by_name(plugin_name: &str, payload: &[u8]) -> Result<Vec<u8>> {
        let env = cluaiz_core::EnvironmentManager::current();
        let plugin_dir = env.plugins_dir().join(plugin_name);
        if plugin_dir.exists() {
            return Self::execute_plugin(&plugin_dir, payload);
        }
        let alt_dir = env.global_dir.join("plugins").join(plugin_name);
        if alt_dir.exists() {
            return Self::execute_plugin(&alt_dir, payload);
        }
        if let Ok(reg) = Self::registry() {
            if let Some(entry) = reg.get_tool(plugin_name) {
                let p = Path::new(&entry.local_dir);
                if p.exists() {
                    return Self::execute_plugin(p, payload);
                }
            }
        }
        Err(anyhow::anyhow!("Plugin '{}' not found in {:?}", plugin_name, plugin_dir))
    }

    /// Calls an external MCP tool via subprocess IPC
    pub async fn call_mcp(mcp_dir: &Path, tool_name: &str, arguments: Value) -> Result<Value> {
        McpClient::call_tool(mcp_dir, tool_name, arguments).await
    }

    /// Calls an external MCP tool by name resolving path from ~/.cluaiz/tools/mcp
    pub async fn call_mcp_by_name(mcp_name: &str, tool_name: &str, arguments: Value) -> Result<Value> {
        let env = cluaiz_core::EnvironmentManager::current();
        let mcp_dir = env.mcp_dir().join(mcp_name);
        if mcp_dir.exists() {
            return Self::call_mcp(&mcp_dir, tool_name, arguments).await;
        }
        let alt_dir = env.global_dir.join("mcp").join(mcp_name);
        if alt_dir.exists() {
            return Self::call_mcp(&alt_dir, tool_name, arguments).await;
        }
        if let Ok(reg) = Self::registry() {
            if let Some(entry) = reg.get_tool(mcp_name) {
                let p = Path::new(&entry.local_dir);
                if p.exists() {
                    return Self::call_mcp(p, tool_name, arguments).await;
                }
            }
        }
        Err(anyhow::anyhow!("MCP server '{}' not found in {:?}", mcp_name, mcp_dir))
    }

    /// Stops the running process of an MCP server (wherever `call_mcp_by_name` would find it)
    pub async fn stop_mcp_server_by_name(mcp_name: &str) {
        let env = cluaiz_core::EnvironmentManager::current();
        let mut dirs = vec![env.mcp_dir().join(mcp_name), env.global_dir.join("mcp").join(mcp_name)];
        if let Ok(Some(entry)) = Self::get_tool(mcp_name) {
            dirs.push(std::path::PathBuf::from(entry.local_dir));
        }
        for dir in dirs {
            McpClient::stop_server(&dir).await;
        }
    }

    /// Discovers MCP tools dynamically by server name
    pub async fn list_mcp_tools_by_name(mcp_name: &str) -> Result<Vec<Value>> {
        let env = cluaiz_core::EnvironmentManager::current();
        let mcp_dir = env.mcp_dir().join(mcp_name);
        if mcp_dir.exists() {
            McpClient::list_tools(&mcp_dir).await
        } else {
            let alt_dir = env.global_dir.join("mcp").join(mcp_name);
            if alt_dir.exists() {
                McpClient::list_tools(&alt_dir).await
            } else {
                Err(anyhow::anyhow!("MCP server '{}' not found in {:?}", mcp_name, mcp_dir))
            }
        }
    }

    /// Compiles prompt tools and instructions for an active session ID
    pub async fn compile_prompt_tools_for_session(session_id: &str) -> CompiledPromptTools {
        ToolPromptCompiler::compile_for_session(session_id).await
    }

    /// Compiles active session tools schema directly into ChatML XML block (FR-1 spec)
    pub async fn compile_prompt_schema(session_id: &str) -> String {
        ToolPromptCompiler::compile_for_session(session_id).await.tools_xml
    }

    /// Compiles prompt tools and instructions for a specific list of tool IDs
    pub async fn compile_prompt_tools(tool_ids: &[String]) -> CompiledPromptTools {
        ToolPromptCompiler::compile_tools(tool_ids).await
    }

    /// Resolves an emitted function name to its host component target (FR-3)
    pub fn resolve_function_target(fn_name: &str, active_tool_ids: &[String]) -> Option<ResolvedToolTarget> {
        ToolPromptCompiler::resolve_target(fn_name, active_tool_ids)
    }

    /// Resolves an emitted function name for an active chat session (FR-3)
    pub fn resolve_function_target_for_session(session_id: &str, fn_name: &str) -> Option<ResolvedToolTarget> {
        let active_ids = Self::get_active_tool_ids_for_session(session_id);
        ToolPromptCompiler::resolve_target(fn_name, &active_ids)
    }

    /// The function of a skill's package that is named like the skill itself (`speech` of the skill
    /// `speech`), as the package writes it
    pub fn function_named_like_skill(skill: &str) -> Option<String> {
        let dir = Self::resolve_component_dir("skill", skill)?;
        let manifest = std::fs::read_to_string(dir.join("package.json")).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        tool_search::listed_functions("skill", &dir, manifest.as_ref())
            .iter()
            .filter_map(|f| f.get("name").and_then(Value::as_str))
            .find(|name| name.eq_ignore_ascii_case(skill.trim()))
            .map(str::to_string)
    }

    /// Formats a tool execution output into standard Market ChatML `<tool_response>` block (FR-4)
    pub fn format_tool_response(name: &str, content: &Value) -> String {
        let json_str = serde_json::to_string(content).unwrap_or_else(|_| "{}".to_string());
        format!("<tool_response>\n{{\"name\": \"{}\", \"content\": {}}}\n</tool_response>", name, json_str)
    }

    /// Formats a raw tool output string into standard Market ChatML `<tool_response>` block (FR-4)
    pub fn format_tool_response_raw(name: &str, raw_content: &str) -> String {
        let content_json: Value = serde_json::from_str(raw_content).unwrap_or_else(|_| {
            serde_json::json!({ "output": raw_content })
        });
        Self::format_tool_response(name, &content_json)
    }

    /// Locates the root directory of a component across registry and filesystem candidates
    pub fn resolve_component_dir(category: &str, name: &str) -> Option<std::path::PathBuf> {
        if let Ok(Some(entry)) = Self::get_tool(name) {
            let p = std::path::PathBuf::from(&entry.local_dir);
            if p.exists() {
                return Some(p);
            }
        }

        let env = cluaiz_core::EnvironmentManager::current();
        let candidates = match category {
            "skill" => vec![
                env.skills_dir().join(name),
                env.global_dir.join("skills").join(name),
            ],
            "plugin" => vec![
                env.plugins_dir().join(name),
                env.global_dir.join("plugins").join(name),
            ],
            "mcp" => vec![
                env.mcp_dir().join(name),
                env.global_dir.join("mcp").join(name),
            ],
            _ => vec![
                env.skills_dir().join(name),
                env.plugins_dir().join(name),
                env.mcp_dir().join(name),
                env.global_dir.join("skills").join(name),
                env.global_dir.join("plugins").join(name),
            ],
        };
        for c in candidates {
            if c.exists() {
                return Some(c);
            }
        }
        None
    }

    /// What the model reads of an MCP result: its text. The full answer repeats it as structured data,
    /// and can carry images as base64, which fill a small model's context with nothing it can read.
    pub fn mcp_text_for_model(result: &str) -> String {
        let Ok(value) = serde_json::from_str::<Value>(result) else {
            return result.to_owned();
        };
        let Some(content) = value.get("content").and_then(Value::as_array) else {
            return result.to_owned();
        };
        // A text that is indented JSON goes without its indentation: the same data in far fewer
        // tokens, which a small context needs
        let texts: Vec<String> = content
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .map(|text| match serde_json::from_str::<Value>(text) {
                Ok(json @ (Value::Object(_) | Value::Array(_))) => json.to_string(),
                _ => text.to_owned(),
            })
            .collect();
        if texts.is_empty() {
            return result.to_owned();
        }
        texts.join("\n")
    }

    /// Unified DRY executor across plugins, MCP servers, skills, and sandboxed terminal commands
    pub async fn execute_tool_by_name(category: &str, name: &str, tool_name: Option<&str>, payload: &str) -> Result<String> {
        let entry = Self::get_tool(name).ok().flatten();
        if entry.as_ref().is_some_and(|t| !t.enabled) {
            anyhow::bail!("Tool '{}' is turned off. Turn it on in Tools to use it.", name);
        }
        let cwd_path = Self::workspace_dir();
        let sec_mode = entry.map(|t| t.security_mode).unwrap_or(SecurityMode::Inherit);

        // 1. Declarative Execution Manifest check (dynamic from tool package.json).
        //    An MCP manifest's `execution` block launches its stdio server, so MCP calls
        //    always go through the MCP client below.
        if let Some(comp_dir) = Self::resolve_component_dir(category, name).filter(|_| category != "mcp") {
            let manifest_path = comp_dir.join("package.json");
            if manifest_path.exists() {
                if let Ok(content) = std::fs::read_to_string(&manifest_path) {
                    if let Ok(val) = serde_json::from_str::<Value>(&content) {
                        if let Some(exec_val) = val.get("execution") {
                            let exec_manifest: ExecutionManifest = serde_json::from_value(exec_val.clone()).unwrap_or_default();
                            let exec_type = exec_manifest.execution_type.as_deref().unwrap_or("script_runner");

                            if exec_type == "script_runner" {
                                tracing::info!("⚡ [ToolsEngine] Dispatching '{}' via dynamic DeclarativeScriptRunner", name);
                                return DeclarativeScriptRunner::execute_with_tool_dir(
                                    &exec_manifest,
                                    payload,
                                    &cwd_path,
                                    Some(&comp_dir),
                                    tool_name,
                                    sec_mode,
                                ).await;
                            }
                        }
                    }
                }
            }
        }

        let is_terminal = category == "terminal" 
            || name == "run_command" 
            || name == "terminal" 
            || name == "bash"
            || tool_name.is_some_and(|t| t == "run_command" || t == "bash" || t == "terminal");

        if is_terminal {
            let parsed_payload: Value = serde_json::from_str(payload).unwrap_or_else(|_| serde_json::json!({ "command": payload }));
            let command = parsed_payload.get("command")
                .or_else(|| parsed_payload.get("cmd"))
                .and_then(|c| c.as_str())
                .unwrap_or(payload);

            let cwd_path = parsed_payload.get("cwd")
                .and_then(|c| c.as_str())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(Self::workspace_dir);

            let sec_mode = Self::get_tool(name)
                .ok()
                .flatten()
                .map(|t| t.security_mode)
                .unwrap_or(SecurityMode::Inherit);

            let stdin_input = parsed_payload.get("stdin")
                .or_else(|| parsed_payload.get("input"))
                .and_then(|i| i.as_str());

            let timeout_opt = parsed_payload.get("timeout")
                .and_then(|t| t.as_u64());

            let venv_dir = RuntimeEnvironmentManager::tool_venv_dir(name);
            let venv_opt = if venv_dir.exists() { Some(venv_dir.as_path()) } else { None };

            let run_result = SandboxTerminalRunner::execute_advanced(command, &cwd_path, sec_mode, venv_opt, stdin_input, timeout_opt, None).await?;
            let output_json = serde_json::to_string_pretty(&run_result)?;
            return Ok(output_json);
        }

        match category {
            "mcp" => {
                let target_tool = tool_name.unwrap_or(name);
                let args: Value = serde_json::from_str(payload).unwrap_or_else(|_| serde_json::json!({ "raw": payload }));

                // Auto-provision environment if local tool directory exists
                if let Ok(Some(entry)) = Self::get_tool(name) {
                    let tool_dir = std::path::PathBuf::from(&entry.local_dir);
                    if tool_dir.exists() && !RuntimeEnvironmentManager::is_environment_ready(&tool_dir, name) {
                        tracing::info!("📦 [ToolsEngine] Auto-provisioning isolated runtime for MCP '{}'", name);
                        let _ = RuntimeEnvironmentManager::provision_environment(&tool_dir, name).await;
                    }
                }

                let result_val = Self::call_mcp_by_name(name, target_tool, args).await?;
                if let Some(s) = result_val.as_str() {
                    Ok(s.to_string())
                } else {
                    Ok(result_val.to_string())
                }
            }
            "skill" => {
                if let Some(tool_dir) = Self::resolve_component_dir("skill", name) {
                    let skill_file = tool_dir.join("SKILL.md");
                    if skill_file.exists() {
                        let content = std::fs::read_to_string(&skill_file)?;
                        return Ok(content);
                    }
                }
                Ok(format!("Skill '{}' active. Ready for workflow execution.", name))
            }
            "plugin" | _ => {
                // A plugin finds its function from the arguments, so a name it does not have would
                // silently run another function: refuse it here
                if let (Some(function), Some(dir)) = (tool_name, Self::resolve_component_dir("plugin", name)) {
                    let functions = plugin_functions(&dir);
                    if !functions.is_empty() && !functions.iter().any(|f| f == function) {
                        anyhow::bail!("Plugin '{}' has no function '{}'. Its functions: {}", name, function, functions.join(", "));
                    }
                }
                // A plugin may wait on the network, and that must not hold up the async workers.
                // Values given for this call go with it to that thread
                let (plugin, input, given) = (name.to_owned(), payload.as_bytes().to_vec(), crate::tool_env::call_values());
                let bytes = tokio::task::spawn_blocking(move || crate::tool_env::for_call_sync(given, || Self::execute_plugin_by_name(&plugin, &input))).await??;
                Ok(String::from_utf8_lossy(&bytes).to_string())
            }
        }
    }
}

/// The function names a plugin's `package.json` lists under `functions`
fn plugin_functions(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|manifest| manifest.get("functions").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|f| f.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod plugin_function_tests {
    #[test]
    fn the_functions_a_plugin_lists_are_read_from_its_package() {
        let dir = std::env::temp_dir().join(format!("cluaiz-fn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"functions": [{"name": "time_now"}, {"name": "calendar"}]}"#).unwrap();
        assert_eq!(super::plugin_functions(&dir), ["time_now", "calendar"]);
        assert!(super::plugin_functions(&dir.join("missing")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
