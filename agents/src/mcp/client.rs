//! MCP client over stdio or Streamable HTTP. Like other MCP hosts, each server is initialized once
//! and then serves any number of requests on the same connection: a stdio server is one long-lived
//! process, an HTTP server one session (`http.rs`). Several servers and several calls per answer
//! reuse what is already running.

use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use serde_json::{json, Value};
use tokio::sync::{oneshot, Mutex, RwLock};
use tokio::time::timeout;
use super::http::HttpSession;
use super::manifest::McpManifestParser;
#[path = "client_call.rs"]
mod calls;

pub(super) use calls::{Frozen, database as call_database};
use once_cell::sync::Lazy;

/// First start can include a package download (`npx -y`, `uvx`), and a server's first call can
/// still be fetching what it needs, so the first call of a new process waits as long
const START_TIMEOUT: Duration = Duration::from_secs(180);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// A server with no request for this long is stopped (started again on its next call)
const IDLE_STOP: Duration = Duration::from_secs(10 * 60);
/// Most servers running at once; starting one more stops the least recently used
const MAX_RUNNING: usize = 4;

#[path = "jobs.rs"]
mod jobs;
use jobs::job;

static MCP_TOOL_CACHE: Lazy<Arc<RwLock<HashMap<PathBuf, Vec<Value>>>>> = Lazy::new(|| {
    Arc::new(RwLock::new(HashMap::new()))
});

/// When the cached tool list of an HTTP server stops being fresh. Stdio servers have none: their
/// `list_changed` notification clears the cache. An HTTP server's message between calls is not
/// received (no standalone stream), so its list expires instead.
static MCP_TOOL_EXPIRY: Lazy<std::sync::Mutex<HashMap<PathBuf, Instant>>> = Lazy::new(Default::default);
/// Freshness of an HTTP server's tool list when it sends no `ttlMs`
const DEFAULT_TOOL_TTL: Duration = Duration::from_secs(300);

/// Spec 2026-07-28 (server `tools/list` result): `ttlMs` is the server's freshness hint for the list
/// (0 means do not reuse it); without it the default applies
fn tool_ttl(result: &Value) -> Duration {
    result.get("ttlMs").and_then(Value::as_u64).map(Duration::from_millis).unwrap_or(DEFAULT_TOOL_TTL)
}

/// Running servers, keyed by their package folder.
static SESSIONS: Lazy<Mutex<HashMap<PathBuf, Running>>> = Lazy::new(|| Mutex::new(HashMap::new()));
/// When each server exited without being stopped (for the restart backoff and "unavailable")
static CRASHES: Lazy<std::sync::Mutex<HashMap<PathBuf, Vec<Instant>>>> = Lazy::new(Default::default);
/// Crashes counted within this window
const CRASH_WINDOW: Duration = Duration::from_secs(10 * 60);
/// This many crashes in the window: the server is not started again until the window passes
const MAX_CRASHES: usize = 3;

/// How long to wait before starting a server again after its recent crashes (1 s after the
/// first, 2 s after the second), or `None` when it crashed `MAX_CRASHES` times in the window
fn restart_wait(crashes: &[Instant], now: Instant) -> Option<Duration> {
    let recent: Vec<&Instant> = crashes.iter().filter(|t| now.duration_since(**t) < CRASH_WINDOW).collect();
    if recent.len() >= MAX_CRASHES {
        return None;
    }
    let Some(last) = recent.iter().max() else { return Some(Duration::ZERO) };
    let backoff = Duration::from_secs(1 << (recent.len() - 1));
    Some(backoff.saturating_sub(now.duration_since(**last)))
}

/// Resolves a bare launcher name such as `npx` or `uvx` the way a shell would. On Windows
/// these are `npx.cmd` / `uvx.exe`, which `CreateProcess` does not find from the bare name,
/// so each PATH directory is tried with the PATHEXT extensions. Other inputs pass through.
fn program_path(command: &str) -> PathBuf {
    let path = Path::new(command);
    if !cfg!(windows) || path.extension().is_some() || path.components().count() > 1 {
        return path.to_path_buf();
    }
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .flat_map(|dir| {
            extensions
                .split(';')
                .filter(|ext| !ext.is_empty())
                .map(move |ext| dir.join(format!("{command}{ext}")))
        })
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| path.to_path_buf())
}

/// `file://` URI of a local folder, as MCP roots expect.
pub(super) fn file_uri(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('\\', "/");
    for (raw, encoded) in [("%", "%25"), (" ", "%20"), ("#", "%23"), ("?", "%3F")] {
        text = text.replace(raw, encoded);
    }
    if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") }
}

type PendingMap = Arc<std::sync::Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

/// One running MCP server and its JSON-RPC connection.
///
/// The pipes are std's: std reads and writes them with overlapped I/O, which is how it opens
/// its end. Each pipe has one owner — a reader thread for stdout and stderr, and a lock for
/// stdin — so no two operations ever run on the same pipe at once.
struct McpSession {
    name: String,
    /// Package folder (the key of the running servers)
    dir: PathBuf,
    /// When the last request was sent
    last_used: std::sync::Mutex<Instant>,
    /// Workspace the server was started in; a different workspace needs a new process.
    workspace: PathBuf,
    /// `None` once stopped: closing stdin is how a stdio server is told to exit.
    stdin: std::sync::Mutex<Option<ChildStdin>>,
    child: std::sync::Mutex<Child>,
    /// The server's processes, ended together (Windows)
    job: Option<job::Job>,
    pending: PendingMap,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    /// Set when the Engine stops it: its exit is then not a crash
    stopping: AtomicBool,
    /// Set once a tool call of this process has been answered
    warm: AtomicBool,
}

impl McpSession {
    async fn start(mcp_dir: &Path) -> Result<Arc<Self>> {
        Self::start_bound(mcp_dir,None).await
    }
    async fn start_bound(mcp_dir: &Path, frozen: Option<Frozen>) -> Result<Arc<Self>> {
        let bound = frozen.is_some();
        let (manifest,fixed_env,workspace) = match frozen {
            Some(snapshot) => (snapshot.manifest,Some(snapshot.env),snapshot.workspace),
            None => (McpManifestParser::parse_file(mcp_dir.join("package.json"))
                .ok_or_else(|| anyhow!("Failed to parse MCP package.json in {:?}", mcp_dir))?,None,crate::ToolsEngine::workspace_dir()),
        };
        let bounded = bound || super::database_guard::is_write(&manifest.name) || matches!(manifest.name.as_str(),"sql-database"|"mongodb");
        let exec = manifest.execution
            .ok_or_else(|| anyhow!("No execution configuration found for MCP in {:?}", mcp_dir))?;
        if exec.command.trim().is_empty() {
            return Err(anyhow!("MCP execution needs a command or a url for {:?}", mcp_dir));
        }

        tracing::info!("🔌 [McpClient] Starting MCP server '{}' in {:?}: {} {:?}",
            manifest.name, workspace, exec.command, exec.args);

        // The server's environment: the system basics, its fixed `execution.env`, and the values
        // named in its `env`. Not the Engine's own: that holds the user's provider keys.
        let own_env = fixed_env.unwrap_or_else(|| {
            let mut env = exec.env.clone();
            env.extend(user_env(mcp_dir, &cluaiz_core::EnvironmentManager::current().config_dir()));
            env
        });
        // OS confinement (bubblewrap on Linux; see execution/os_sandbox.rs)
        let mcp_id = mcp_dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let network = crate::execution::os_sandbox::tool_network(&cluaiz_core::EnvironmentManager::current().config_dir(), "mcp", &mcp_id, mcp_dir);
        let policy = crate::execution::os_sandbox::SandboxPolicy::for_tool(&workspace, mcp_dir, network);
        let program = program_path(&exec.command);
        let confined = crate::execution::os_sandbox::confine_here(&program.to_string_lossy(), &exec.args, &policy)?;
        let mut cmd = Command::new(&confined.program);
        #[cfg(unix)]
        if bound { use std::os::unix::process::CommandExt; cmd.process_group(0); }
        // Servers start in the open workspace, as other MCP clients do. The package folder
        // holds Cluaiz's own package.json, which npm would read as an npm project.
        cmd.args(&confined.args)
            .current_dir(&workspace)
            .env_clear()
            .envs(crate::execution::environment::EnvironmentResolver::for_tool(&own_env))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }

        let mut child = cmd.spawn()
            .map_err(|e| anyhow!("Failed to spawn MCP server '{}' ({}): {}", manifest.name, exec.command, e))?;
        let job = job::Job::of(&child);
        let stdin = child.stdin.take().ok_or_else(|| anyhow!("Failed to open MCP stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("Failed to open MCP stdout"))?;
        if let Some(mut stderr) = child.stderr.take() {
            let name = manifest.name.clone();
            std::thread::spawn(move || {
                if bounded { let _ = std::io::copy(&mut stderr,&mut std::io::sink()); return; }
                for line in BufReader::new(stderr).lines().map_while(|line| line.ok()) {
                    if super::database_guard::is_write(&name) { continue; }
                    tracing::debug!("[MCP {} stderr] {}", name, line);
                }
            });
        }

        let session = Arc::new(Self {
            name: manifest.name.clone(),
            dir: mcp_dir.to_path_buf(),
            last_used: std::sync::Mutex::new(Instant::now()),
            workspace,
            stdin: std::sync::Mutex::new(Some(stdin)),
            child: std::sync::Mutex::new(child),
            job,
            pending: Arc::new(std::sync::Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
            alive: Arc::new(AtomicBool::new(true)),
            stopping: AtomicBool::new(false),
            warm: AtomicBool::new(false),
        });
        let mut startup = calls::Owned { session:session.clone(),armed:bound };

        // One reader owns stdout: responses go to their waiting request, server requests
        // are answered, notifications are logged.
        let reader_session = session.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(line)) = super::framing::line(&mut reader,bounded.then_some(1 << 20)) {
                let Ok(message) = serde_json::from_str::<Value>(line.trim()) else { continue };
                let id = message.get("id").cloned();
                match (message.get("method").and_then(|m| m.as_str()), id) {
                    (Some(method), Some(id)) => {
                        if let Err(e) = reader_session.answer_server_request(method, id) {
                            tracing::warn!("⚠️ [McpClient] '{}' could not answer {}: {}", reader_session.name, method, e);
                        }
                    }
                    (Some("notifications/tools/list_changed"), None) => {
                        // The server's functions changed: the next listing asks it again
                        tracing::info!("🔌 [McpClient] '{}' changed its tool list", reader_session.name);
                        MCP_TOOL_CACHE.blocking_write().remove(&reader_session.dir);
                        let _ = std::fs::remove_file(tools_list_cache(&reader_session.dir));
                    }
                    (Some(method), None) => tracing::debug!("[MCP {}] notification {}", reader_session.name, method),
                    (None, Some(id)) => {
                        let waiter = id.as_u64().and_then(|id| reader_session.pending.lock().ok()?.remove(&id));
                        if let Some(waiter) = waiter {
                            let _ = waiter.send(message);
                        }
                    }
                    (None, None) => {}
                }
            }
            // Stdout closed: the server exited. Waiting requests fail when their senders drop.
            reader_session.alive.store(false, Ordering::SeqCst);
            if let Ok(mut pending) = reader_session.pending.lock() {
                pending.clear();
            }
            if reader_session.stopping.load(Ordering::SeqCst) {
                tracing::info!("🔌 [McpClient] MCP server '{}' exited", reader_session.name);
            } else {
                // Not stopped by the Engine: a crash. The next call starts it again (with a backoff)
                tracing::warn!("⚠️ [McpClient] MCP server '{}' exited on its own; it restarts on the next call", reader_session.name);
                if let Ok(mut crashes) = CRASHES.lock() {
                    crashes.entry(reader_session.dir.clone()).or_default().push(Instant::now());
                }
            }
        });

        // Version negotiation (MCP spec): a server that does not speak this one answers with the
        // one it does, and the calls the Engine makes (tools/list, tools/call) are the same in each
        session.request("initialize", json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "roots": { "listChanged": true } },
            "clientInfo": { "name": "cluaiz-engine", "version": cluaiz_core::VERSION }
        }), START_TIMEOUT).await
            .map_err(|e| anyhow!("MCP server '{}' did not initialize: {}", manifest.name, e))?;
        session.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        startup.armed = false;
        Ok(session)
    }

    /// Writes one JSON-RPC message line. Lines are small, so the write does not wait on the
    /// server unless its input buffer is full.
    fn send(&self, message: &Value) -> Result<()> {
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        let mut guard = self.stdin.lock().map_err(|_| anyhow!("MCP stdin lock poisoned"))?;
        let stdin = guard.as_mut().ok_or_else(|| anyhow!("MCP server '{}' was stopped", self.name))?;
        stdin.write_all(line.as_bytes())?;
        stdin.flush()?;
        Ok(())
    }

    /// Sends a request and waits for its response; a JSON-RPC error becomes `Err`.
    async fn request(&self, method: &str, params: Value, limit: Duration) -> Result<Value> {
        if let Ok(mut last_used) = self.last_used.lock() {
            *last_used = Instant::now();
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().map_err(|_| anyhow!("MCP request table poisoned"))?.insert(id, tx);
        if let Err(e) = self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})) {
            self.forget(id);
            return Err(anyhow!("Failed to send {} to MCP server '{}': {}", method, self.name, e));
        }
        let response = match timeout(limit, rx).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => return Err(anyhow!("MCP server '{}' exited before answering {}", self.name, method)),
            Err(_) => {
                self.forget(id);
                return Err(anyhow!("Timeout ({}s) waiting for MCP server '{}' to answer {}", limit.as_secs(), self.name, method));
            }
        };
        if let Some(error) = response.get("error") {
            return Err(anyhow!("MCP error: {}", error));
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    fn forget(&self, id: u64) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&id);
        }
    }

    /// `roots/list` returns the open workspace; other server requests get "method not found".
    fn answer_server_request(&self, method: &str, id: Value) -> Result<()> {
        let reply = if method == "roots/list" {
            let name = self.workspace.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            json!({"jsonrpc": "2.0", "id": id, "result": {"roots": [{"uri": file_uri(&self.workspace), "name": name}]}})
        } else {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Method not found: {method}")}})
        };
        self.send(&reply)
    }

    /// Closes stdin and ends the process. Launchers such as `npx.cmd` run the server as a
    /// child of their own, which exits when its stdin closes.
    fn idle_for(&self) -> Duration {
        self.last_used.lock().map(|t| t.elapsed()).unwrap_or_default()
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut stdin) = self.stdin.lock() {
            stdin.take();
        }
        // The whole tree: ending only the launcher leaves the server running
        if let Some(job) = &self.job {
            job.end();
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A running server of either kind; everything outside `start_server` and `request` treats them alike.
#[derive(Clone)]
enum Running {
    Stdio(Arc<McpSession>),
    Http(Arc<HttpSession>),
}

impl Running {
    fn name(&self) -> &str {
        match self {
            Running::Stdio(s) => &s.name,
            Running::Http(s) => &s.name,
        }
    }
    fn alive(&self) -> bool {
        match self {
            Running::Stdio(s) => s.alive.load(Ordering::SeqCst),
            Running::Http(s) => s.alive.load(Ordering::SeqCst),
        }
    }
    fn workspace(&self) -> &Path {
        match self {
            Running::Stdio(s) => &s.workspace,
            Running::Http(s) => s.workspace(),
        }
    }
    fn idle_for(&self) -> Duration {
        match self {
            Running::Stdio(s) => s.idle_for(),
            Running::Http(s) => s.idle_for(),
        }
    }
    fn stop(&self) {
        match self {
            Running::Stdio(s) => s.stop(),
            Running::Http(s) => s.stop(),
        }
    }
    fn warm(&self) -> &AtomicBool {
        match self {
            Running::Stdio(s) => &s.warm,
            Running::Http(s) => &s.warm,
        }
    }
    async fn request(&self, method: &str, params: Value, limit: Duration) -> Result<Value> {
        match self {
            Running::Stdio(s) => s.request(method, params, limit).await,
            Running::Http(s) => s.request(method, params, limit).await,
        }
    }
}

/// Starts the server a package describes: an HTTP session when its `execution` has a `url`,
/// otherwise the stdio process named by `command`.
async fn start_server(mcp_dir: &Path) -> Result<Running> {
    let manifest = McpManifestParser::parse_file(mcp_dir.join("package.json"))
        .ok_or_else(|| anyhow!("Failed to parse MCP package.json in {:?}", mcp_dir))?;
    let Some(url) = manifest.execution.as_ref().and_then(|exec| exec.url.clone()) else {
        return Ok(Running::Stdio(McpSession::start(mcp_dir).await?));
    };
    let exec = manifest.execution.unwrap_or_default();
    if !exec.command.trim().is_empty() {
        tracing::warn!("⚠️ [McpClient] '{}' has both a url and a command; the url is used", manifest.name);
    }
    // `${NAME}` in a header value comes from the settings the package names in `env`, as for a stdio server
    let values = if exec.headers.values().any(|v| v.contains("${")) {
        let mut values = exec.env.clone();
        values.extend(user_env(mcp_dir, &cluaiz_core::EnvironmentManager::current().config_dir()));
        values
    } else {
        HashMap::new()
    };
    let headers = exec.headers.iter()
        .map(|(key, value)| Ok((key.clone(), expand_values(value, &values)
            .map_err(|name| anyhow!("MCP server '{}': header '{}' needs the setting {}, which has no value", manifest.name, key, name))?)))
        .collect::<Result<HashMap<_, _>>>()?;
    tracing::info!("🔌 [McpClient] Connecting to MCP server '{}' over HTTP", manifest.name);
    // The server's tool list changed: the next listing asks it again
    let changed_dir = mcp_dir.to_path_buf();
    let on_list_changed: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let dir = changed_dir.clone();
        tokio::spawn(async move {
            MCP_TOOL_CACHE.write().await.remove(&dir);
            let _ = std::fs::remove_file(tools_list_cache(&dir));
        });
    });
    let session = HttpSession::connect(&manifest.name, &url, &headers, crate::ToolsEngine::workspace_dir(), on_list_changed, START_TIMEOUT).await?;
    Ok(Running::Http(session))
}

/// `value` with each `${NAME}` replaced from `values`; `Err(NAME)` for a name without a value
fn expand_values(value: &str, values: &HashMap<String, String>) -> std::result::Result<String, String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let Some(len) = rest[start + 2..].find('}') else { break };
        let name = &rest[start + 2..start + 2 + len];
        out.push_str(&rest[..start]);
        out.push_str(values.get(name).ok_or_else(|| name.to_string())?);
        rest = &rest[start + 3 + len..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The running server for `mcp_dir`, started (or restarted after an exit or a workspace
/// change) when needed.
async fn session_for(mcp_dir: &Path) -> Result<Running> {
    start_idle_reaper();
    let workspace = crate::ToolsEngine::workspace_dir();
    let mut sessions = SESSIONS.lock().await;
    if let Some(existing) = sessions.get(mcp_dir) {
        if existing.alive() && existing.workspace() == workspace {
            return Ok(existing.clone());
        }
        existing.stop();
        sessions.remove(mcp_dir);
    }
    // Room for one more: stop the server that was used least recently
    while sessions.len() >= MAX_RUNNING {
        let Some(oldest) = sessions.iter().max_by_key(|(_, s)| s.idle_for()).map(|(dir, _)| dir.clone()) else {
            break;
        };
        if let Some(stopped) = sessions.remove(&oldest) {
            tracing::info!("🔌 [McpClient] Stopping '{}' to stay within {} running servers", stopped.name(), MAX_RUNNING);
            stopped.stop();
        }
    }
    // After crashes: wait a little before starting it again, and not at all after MAX_CRASHES
    let crashes = CRASHES.lock().map(|c| c.get(mcp_dir).cloned().unwrap_or_default()).unwrap_or_default();
    match restart_wait(&crashes, Instant::now()) {
        None => return Err(anyhow!(
            "MCP server in {:?} crashed {} times in the last {} minutes; it is not started again for now",
            mcp_dir, MAX_CRASHES, CRASH_WINDOW.as_secs() / 60
        )),
        Some(wait) if !wait.is_zero() => tokio::time::sleep(wait).await,
        Some(_) => {}
    }
    let session = start_server(mcp_dir).await?;
    sessions.insert(mcp_dir.to_path_buf(), session.clone());
    Ok(session)
}

/// Stops servers that have been idle for `IDLE_STOP` (checked every minute on its own thread)
fn start_idle_reaper() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(60));
            let mut sessions = SESSIONS.blocking_lock();
            let idle: Vec<PathBuf> = sessions
                .iter()
                .filter(|(_, session)| session.idle_for() >= IDLE_STOP || !session.alive())
                .map(|(dir, _)| dir.clone())
                .collect();
            for dir in idle {
                if let Some(session) = sessions.remove(&dir) {
                    tracing::info!("🔌 [McpClient] Stopping idle MCP server '{}'", session.name());
                    session.stop();
                }
            }
        });
    });
}

/// A one-off server (a call with its own setting values), stopped however its call ends
struct StopOnDrop(Running);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// Tells a one-off call's task that its caller is gone; a call that already ended ignores it
struct CancelOnDrop(Arc<tokio::sync::Notify>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

/// Subprocess IPC client communicating with external MCP servers over stdio with full JSON-RPC 2.0 protocol handshake
/// Most `tools/list` pages read from one server
const MAX_TOOL_PAGES: usize = 50;

pub struct McpClient;

impl McpClient {
    /// Discovers tools from an MCP server conforming to JSON-RPC 2.0 `tools/list`
    pub async fn list_tools(mcp_dir: &Path) -> Result<Vec<Value>> {
        if let Some(tools) = super::database_guard::catalog(mcp_dir.file_name().and_then(|name|name.to_str()).unwrap_or(""),
            &crate::tool_env::manifest_in(mcp_dir)).map_err(anyhow::Error::msg)? { return Ok(tools); }
        let manifest_path = mcp_dir.join("package.json");

        // 1. Check in-memory cache first
        let cache_key = mcp_dir.to_path_buf();
        {
            let cache = MCP_TOOL_CACHE.read().await;
            let stale = MCP_TOOL_EXPIRY.lock().map(|e| e.get(&cache_key).is_some_and(|t| Instant::now() >= *t)).unwrap_or(false);
            if let (Some(cached_tools), false) = (cache.get(&cache_key), stale) {
                return Ok(cached_tools.clone());
            }
        }

        // 2. Check if static tools exist in package.json
        if let Ok(content) = std::fs::read_to_string(&manifest_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(tools_arr) = val.get("tools").and_then(|t| t.as_array()) {
                    if !tools_arr.is_empty() {
                        let tools = tools_arr.clone();
                        let mut cache = MCP_TOOL_CACHE.write().await;
                        cache.insert(cache_key, tools.clone());
                        return Ok(tools);
                    }
                }
            }
        }

        // 3. Ask the running server
        let session = session_for(mcp_dir).await?;
        // A large server lists its tools in pages (MCP spec: `nextCursor`)
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        let mut ttl = DEFAULT_TOOL_TTL;
        for _ in 0..MAX_TOOL_PAGES {
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let result = session.request("tools/list", params, REQUEST_TIMEOUT).await?;
            ttl = ttl.min(tool_ttl(&result));
            tools.extend(result.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default());
            let next = result.get("nextCursor").and_then(|c| c.as_str()).filter(|c| !c.is_empty()).map(str::to_owned);
            if next.is_none() || next == cursor {
                break;
            }
            cursor = next;
        }
        let tools = match exposed_tools(mcp_dir) {
            Some(exposed) => only_exposed(tools, &exposed),
            None => tools,
        };

        // Kept on disk so tool matching knows the functions after a restart, without starting
        // the server. It is only read for matching; loading always asks the running server.
        let saved = tools_list_cache(mcp_dir);
        if let Some(dir) = saved.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&saved, serde_json::to_vec(&tools).unwrap_or_default()) {
            tracing::warn!("⚠️ [McpClient] Could not save the tool list of {:?}: {}", mcp_dir, e);
        }

        if let Ok(mut expiry) = MCP_TOOL_EXPIRY.lock() {
            match session {
                Running::Http(_) => expiry.insert(cache_key.clone(), Instant::now() + ttl),
                Running::Stdio(_) => expiry.remove(&cache_key),
            };
        }
        let mut cache = MCP_TOOL_CACHE.write().await;
        cache.insert(cache_key, tools.clone());
        Ok(tools)
    }

    /// Clears the discovered tool cache
    pub async fn clear_tool_cache() {
        let mut cache = MCP_TOOL_CACHE.write().await;
        cache.clear();
    }

    /// Stops the running server of `mcp_dir` (if any) and forgets its tools, e.g. when the
    /// package is removed or replaced.
    pub async fn stop_server(mcp_dir: &Path) {
        if let Some(session) = SESSIONS.lock().await.remove(mcp_dir) {
            session.stop();
        }
        MCP_TOOL_CACHE.write().await.remove(mcp_dir);
    }

    /// Calls a tool on the server's running process
    pub async fn call_tool(mcp_dir: &Path, tool_name: &str, arguments: Value) -> Result<Value> {
        anyhow::ensure!(!mcp_dir.file_name().and_then(|name|name.to_str()).is_some_and(super::database_guard::is_write),
            "SQL writes require the trusted exact approval path");
        anyhow::ensure!(!crate::tool_env::manifest_in(mcp_dir)["id"].as_str().is_some_and(super::database_guard::is_write),
            "Database writes require the trusted exact approval path");
        if let Some(exposed) = exposed_tools(mcp_dir) {
            check_exposed(&exposed, tool_name, &arguments)?;
        }
        // Setting values for this call only: the shared server was started with the usual ones, so
        // this call gets a server of its own, started with these, and stopped after the answer.
        // It runs in a task of its own, which is never dropped half way: when the caller drops the
        // call (a step timeout, a cancelled run), the task still finishes the start and then stops
        // the server at once, so no process keeps the values
        let values = crate::tool_env::call_values();
        if !values.is_empty() {
            let (dir, name) = (mcp_dir.to_path_buf(), tool_name.to_string());
            let cancel = Arc::new(tokio::sync::Notify::new());
            let cancelled = cancel.clone();
            let task = tokio::spawn(crate::tool_env::for_call(values, async move {
                let server = StopOnDrop(start_server(&dir).await?);
                tokio::select! {
                    result = server.0.request("tools/call", json!({ "name": name, "arguments": arguments }), START_TIMEOUT) => calls::checked(result.map_err(|e| anyhow!("MCP tool error: {}", e))?, &name),
                    _ = cancelled.notified() => Err(anyhow!("the call was cancelled")),
                }
            }));
            let _cancel = CancelOnDrop(cancel);
            return task.await.map_err(|e| anyhow!("MCP tool call failed: {e}"))?;
        }
        let session = session_for(mcp_dir).await?;
        let limit = if session.warm().load(Ordering::SeqCst) { REQUEST_TIMEOUT } else { START_TIMEOUT };
        let result = session.request("tools/call", json!({ "name": tool_name, "arguments": arguments }), limit).await
            .map_err(|e| anyhow!("MCP tool error: {}", e))?;
        session.warm().store(true, Ordering::SeqCst);

        calls::checked(result,tool_name)
    }

    /// Whether the server crashed so often lately that it is not started again for now
    pub fn is_unavailable(mcp_dir: &Path) -> bool {
        CRASHES.lock().map(|c| c.get(mcp_dir).is_some_and(|t| restart_wait(t, Instant::now()).is_none())).unwrap_or(false)
    }

    /// Synchronously retrieves cached or statically defined MCP tools without spawning a child process
    pub fn get_cached_tools(mcp_dir: &Path) -> Option<Vec<Value>> {
        let cache_key = mcp_dir.to_path_buf();
        if let Ok(cache) = MCP_TOOL_CACHE.try_read() {
            if let Some(tools) = cache.get(&cache_key) {
                return Some(tools.clone());
            }
        }
        if let Some(tools) = std::fs::read(tools_list_cache(mcp_dir))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<Value>>(&bytes).ok())
        {
            return Some(tools);
        }
        let manifest_path = mcp_dir.join("package.json");
        if let Ok(content) = std::fs::read_to_string(&manifest_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(tools_arr) = val.get("tools").and_then(|t| t.as_array()) {
                    if !tools_arr.is_empty() {
                        return Some(tools_arr.clone());
                    }
                }
            }
        }
        None
    }

    /// The functions a package names in `expose`, for a server whose real list is not known yet
    /// (it never ran here). Each has its name, an input schema with the allowed inputs, and
    /// `x-cluaiz-declared: true`. Nothing is known about what it does, so each counts the strict
    /// way: not read-only, and reading private data (`x-cluaiz-declared`); a package that asks
    /// for `permissions.network` also gets `openWorldHint: true`. Lets a catalog know the function
    /// without starting the server; the real list replaces it once a running server answered
    /// `tools/list`.
    pub fn declared_tools(mcp_dir: &Path) -> Option<Vec<Value>> {
        let exposed = exposed_tools(mcp_dir)?;
        let network = crate::tool_env::manifest_in(mcp_dir).pointer("/permissions/network").is_some();
        let mut names: Vec<&String> = exposed.keys().collect();
        names.sort();
        let tools: Vec<Value> = names
            .into_iter()
            .map(|name| {
                let properties: serde_json::Map<String, Value> = exposed[name].iter().map(|input| (input.clone(), json!({}))).collect();
                let mut tool = json!({ "name": name, "inputSchema": { "type": "object", "properties": properties, "additionalProperties": false }, "x-cluaiz-declared": true });
                if network {
                    tool["annotations"] = json!({ "openWorldHint": true });
                }
                tool
            })
            .collect();
        (!tools.is_empty()).then_some(tools)
    }
}

/// The values of the settings named in the package's `env`: the system environment first, then
/// what the user saved with `cluaiz mcp config`. Only those names, so a package cannot read
/// another's values or anything else the user keeps there.
fn user_env(mcp_dir: &Path, config_dir: &Path) -> HashMap<String, String> {
    let id = mcp_dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    crate::tool_env::values(&id, &crate::tool_env::manifest_in(mcp_dir), config_dir)
}

/// `expose` in a package: the only tools of the server the model gets, each with the only inputs
/// it may set. A server can offer far more than a small model has room for, and inputs a model
/// must not touch. Without `expose`, everything the server offers is offered.
fn exposed_tools(mcp_dir: &Path) -> Option<HashMap<String, Vec<String>>> {
    let text = std::fs::read_to_string(mcp_dir.join("package.json")).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    serde_json::from_value(manifest.get("expose")?.clone()).ok()
}

fn only_exposed(tools: Vec<Value>, exposed: &HashMap<String, Vec<String>>) -> Vec<Value> {
    tools
        .into_iter()
        .filter_map(|mut tool| {
            let inputs = exposed.get(tool.get("name")?.as_str()?)?;
            if let Some(schema) = tool.get_mut("inputSchema") {
                if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
                    properties.retain(|name, _| inputs.contains(name));
                }
                if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
                    required.retain(|name| name.as_str().is_some_and(|name| inputs.iter().any(|i| i == name)));
                }
            }
            Some(tool)
        })
        .collect()
}

/// A call outside `expose` is refused here, whatever the model or a program sends
fn check_exposed(exposed: &HashMap<String, Vec<String>>, tool: &str, arguments: &Value) -> Result<()> {
    let Some(inputs) = exposed.get(tool) else {
        return Err(anyhow!("This package does not offer the tool '{tool}'"));
    };
    if let Some(arguments) = arguments.as_object() {
        if let Some(name) = arguments.keys().find(|name| !inputs.contains(name)) {
            return Err(anyhow!("The tool '{tool}' does not accept the input '{name}' here"));
        }
    }
    Ok(())
}

/// The server's last tool list on disk (inside the package's cache folder, so a reinstall or
/// a full cache clear removes it)
fn tools_list_cache(mcp_dir: &Path) -> PathBuf {
    mcp_dir.join(".cache").join("tools_list.json")
}

#[cfg(test)]
mod tests {
    #[test]
    fn tool_ttl_follows_ttl_ms_else_default() {
        assert_eq!(super::tool_ttl(&serde_json::json!({"ttlMs": 1500})), std::time::Duration::from_millis(1500));
        assert_eq!(super::tool_ttl(&serde_json::json!({"ttlMs": 0})), std::time::Duration::ZERO);
        assert_eq!(super::tool_ttl(&serde_json::json!({})), super::DEFAULT_TOOL_TTL);
    }

    use super::*;

    #[test]
    fn user_env_gives_only_the_named_values_of_this_package() {
        let root = std::env::temp_dir().join(format!("cluaiz-env-{}", uuid::Uuid::new_v4()));
        let dir = root.join("server");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"env":{"WANTED":{"info":"a value"}}}"#).unwrap();
        std::fs::write(
            root.join("tool_settings.json"),
            r#"{"server":{"WANTED":"1","OTHER":"2"},"another":{"WANTED":"3"}}"#,
        )
        .unwrap();
        assert_eq!(user_env(&dir, &root), HashMap::from([("WANTED".to_string(), "1".to_string())]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn header_values_expand_named_settings() {
        let values = HashMap::from([("TOKEN".to_string(), "abc".to_string())]);
        assert_eq!(expand_values("Bearer ${TOKEN}", &values).unwrap(), "Bearer abc");
        assert_eq!(expand_values("plain", &values).unwrap(), "plain");
        assert_eq!(expand_values("${OTHER}", &values), Err("OTHER".to_string()));
    }

    #[test]
    fn expose_limits_tools_and_inputs() {
        let exposed = HashMap::from([("open".to_string(), vec!["url".to_string()])]);
        let tools = vec![
            json!({"name": "open", "inputSchema": {"properties": {"url": {}, "extraArgs": {}}, "required": ["url", "extraArgs"]}}),
            json!({"name": "eval", "inputSchema": {"properties": {"script": {}}}}),
        ];
        let kept = only_exposed(tools, &exposed);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["inputSchema"], json!({"properties": {"url": {}}, "required": ["url"]}));

        assert!(check_exposed(&exposed, "open", &json!({"url": "https://a"})).is_ok());
        assert!(check_exposed(&exposed, "open", &json!({"extraArgs": ["--x"]})).is_err());
        assert!(check_exposed(&exposed, "eval", &json!({"script": "1"})).is_err());
    }

    #[test]
    fn declared_tools_come_from_expose_until_the_server_listed_its_own() {
        let dir = std::env::temp_dir().join(format!("cluaiz-declared-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // No package.json, or no expose: nothing declared
        assert_eq!(McpClient::declared_tools(&dir), None);
        std::fs::write(dir.join("package.json"), r#"{"expose":{"find":["database","filter"],"aggregate":[]}}"#).unwrap();
        let declared = McpClient::declared_tools(&dir).unwrap();
        assert_eq!(declared, vec![
            json!({"name": "aggregate", "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}, "x-cluaiz-declared": true}),
            json!({"name": "find", "inputSchema": {"type": "object", "properties": {"database": {}, "filter": {}}, "additionalProperties": false}, "x-cluaiz-declared": true}),
        ]);
        // No cache file was written, and nothing claims to be read-only
        assert!(!tools_list_cache(&dir).exists());
        assert!(declared.iter().all(|tool| tool.get("annotations").is_none()));
        // A package that asks for the network: each function reaches it
        std::fs::write(dir.join("package.json"), r#"{"permissions":{"network":{"allow":false}},"expose":{"find":[]}}"#).unwrap();
        let declared = McpClient::declared_tools(&dir).unwrap();
        assert_eq!(declared[0]["annotations"], json!({"openWorldHint": true}));
        assert_eq!(declared[0].pointer("/annotations/readOnlyHint"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_restart_backoff_and_unavailable() {
        let now = Instant::now();
        let ago = |s: u64| now - Duration::from_secs(s);
        assert_eq!(restart_wait(&[], now), Some(Duration::ZERO));
        // One crash just now: 1 s; long ago: at once
        assert_eq!(restart_wait(&[now], now), Some(Duration::from_secs(1)));
        assert_eq!(restart_wait(&[ago(5)], now), Some(Duration::ZERO));
        // Two recent crashes: 2 s after the last
        assert_eq!(restart_wait(&[ago(30), ago(1)], now), Some(Duration::from_secs(1)));
        // Three in the window: unavailable; outside the window they no longer count
        assert_eq!(restart_wait(&[ago(100), ago(50), ago(10)], now), None);
        assert_eq!(restart_wait(&[ago(700), ago(650), ago(10)], now), Some(Duration::ZERO));
    }
}
