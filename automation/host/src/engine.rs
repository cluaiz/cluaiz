//! The StepHost: how a run's steps reach the Engine. Only public doors are used: CEP methods
//! through the dispatcher (scopes, folder roots, approvals and the audit log apply, as for any
//! caller), the chat pipeline for `ask`, and the approval store for questions to the user.

use crate::catalog::Snapshot;
use crate::folders::{self, Places};
use async_trait::async_trait;
use axum::extract::State;
use axum::Json;
use cluaiz_api::cep::CallCtx;
use cluaiz_api::AppState;
use cluaiz_automation::host::{AskAnswer, AskRequest, Catalog, ChatEnd, ChatSession, CodeCall, AutomationCall, HostEvent, OwnerAnswer, OwnerQuestion, RunInfo, StepHost};
use cluaiz_automation::permissions::{self, SCOPE_ORDER};
use cluaiz_automation::validate::uses::parse_tool;
use cluaiz_automation::{AutomationError, Kind};
use cluaiz_cep::envelope::Meta as CallMeta;
use cluaiz_cep::error as code;
use cluaiz_cep::{CepError, OnDenied, Principal, Scope};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How long a step waits for a CEP task it started, in one `tasks.result` call
const TASK_POLL_MS: u64 = 30_000;
/// The longest answer body read from the chat pipeline
const MAX_ANSWER_BYTES: usize = 64 << 20;

/// The path parameters of the `fs.*` methods
const HOME_PATHS: [&str; 4] = ["path", "root", "from", "to"];

pub struct EngineDoor {
    pub state: Arc<AppState>,
    pub catalog: Snapshot,
}

/// `~` in an automation's paths is the home folder (docs/automation/permissions.md)
pub(crate) fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\'])) {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(path),
    }
}

/// The run's principal: the automation's scopes (never admin) and its folders that still lead where
/// the user confirmed them, plus the folders of the
/// tools it may run (the Engine checks a tool's folder against the caller's roots)
pub fn principal(run: &RunInfo, workspace: &Path) -> Principal {
    let list = |field: &str| -> Vec<String> { run.permissions.get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect() };
    let scopes: Vec<Scope> = SCOPE_ORDER
        .iter()
        .filter(|s| permissions::allows_scope(&run.permissions, s))
        .map(|s| match *s {
            "write" => Scope::Write,
            "exec" => Scope::Exec,
            _ => Scope::Read,
        })
        .collect();
    let mut roots = folders::granted(&run.permissions, workspace);
    // Made by the Engine, so its full form is asked for as a granted folder's is
    roots.extend(run.files.iter().filter_map(|f| cluaiz_api::cep::roots::resolve(&f.to_string_lossy(), workspace, false).ok()));
    for tool in list("tools") {
        let dir = if tool == "*" {
            Some(cluaiz_core::EnvironmentManager::current().tools_dir())
        } else {
            let name = tool.trim_end_matches('*').trim_end_matches('/');
            parse_tool(&format!("{name}/x")).or_else(|_| parse_tool(name)).ok().and_then(|t| cluaiz_agents::ToolsEngine::resolve_component_dir(&t.kind, &t.name))
        };
        if let Some(root) = dir.and_then(|d| cluaiz_api::cep::roots::resolve(&d.to_string_lossy(), workspace, false).ok()) {
            roots.push(root);
        }
    }
    Principal { groups: None, id: format!("automation:{}", run.automation), user: format!("u_automation_{}", run.automation.replace(|c: char| !c.is_ascii_alphanumeric(), "_")), scopes, roots: Some(roots), on_denied: OnDenied::Error, owner: false }
}

/// A CEP error as a step error, with its `data` kept in `details`
pub fn step_error(error: CepError) -> AutomationError {
    let kind = match error.code {
        code::INVALID_PARAMS => Kind::InvalidInput,
        code::NOT_FOUND | code::METHOD_NOT_FOUND => Kind::NotFound,
        code::FORBIDDEN | code::UNAUTHENTICATED => Kind::Permission,
        code::APPROVAL_REQUIRED => Kind::ApprovalRejected,
        code::CONFLICT => Kind::Conflict,
        code::TOO_LARGE => Kind::Limit,
        code::TIMEOUT => Kind::Timeout,
        code::CANCELLED => Kind::Cancelled,
        _ => Kind::Unavailable,
    };
    let data = error.data.clone().unwrap_or(Value::Null);
    let kind = if data.get("type").and_then(Value::as_str) == Some("tool_operation_failed") { Kind::Tool } else { kind };
    AutomationError::new(kind, error.message).with_details(data)
}

impl EngineDoor {
    async fn invoke(&self, principal: &Arc<Principal>, method: &str, params: Map<String, Value>, approval: Option<String>) -> Result<Value, CepError> {
        let ctx = CallCtx { state: self.state.clone(), remote: false };
        // A step's timeout or cancel ends the method too (a one-off tool server stops with it)
        self.state.cep.invoke(ctx, principal.clone(), method, params, CallMeta { approval, stop_with_caller: true, ..Default::default() }).await
    }

    /// Waits for the user's answer to an approval, as long as the approval is open; `None` when
    /// nobody answered in time
    pub(crate) async fn wait_for(&self, approval_id: &str, expires_at: Option<&str>) -> Option<cluaiz_cep::approval::Decision> {
        let approvals = &self.state.cep.shared().approvals;
        let waiter = approvals.wait(approval_id);
        let left = expires_at.and_then(chrono_left_ms).unwrap_or(300_000);
        // Stops waiting (and forgets the question) also when the step is cancelled
        let forget = ForgetOnDrop { approvals, id: approval_id };
        let answer = match tokio::time::timeout(Duration::from_millis(left), waiter).await {
            Ok(Ok(decision)) => Some(decision),
            _ => None,
        };
        if answer.is_some() {
            std::mem::forget(forget);
        }
        answer
    }
}

/// Forgets a still-open approval when its waiter goes away (cancel, timeout)
struct ForgetOnDrop<'a> {
    approvals: &'a cluaiz_cep::ApprovalStore,
    id: &'a str,
}

impl Drop for ForgetOnDrop<'_> {
    fn drop(&mut self) {
        self.approvals.forget(self.id);
    }
}

/// Milliseconds until an RFC 3339 time
fn chrono_left_ms(expires_at: &str) -> Option<u64> {
    let at = cluaiz_automation::expr::values::parse_time(expires_at)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    u64::try_from(at.timestamp_millis() - now).ok()
}

#[async_trait]
impl StepHost for EngineDoor {
    async fn check_run(&self, run: &RunInfo, parent: &Value) -> Result<(), AutomationError> {
        crate::cross_project::check_run(&crate::service::get(&self.state), run, parent)
    }

    async fn call(&self, run: &RunInfo, method: &str, params: Value) -> Result<Value, AutomationError> {
        let workspace = cluaiz_agents::workspace::project_operation(run.project_id.as_deref().unwrap_or(&run.project))
            .map_err(|error| AutomationError::new(Kind::Unavailable, error))?.root.clone();
        let principal = Arc::new(principal(run, &workspace));
        let mut params = match params {
            Value::Object(map) => map,
            Value::Null => Map::new(),
            other => return Err(AutomationError::new(Kind::InvalidInput, format!("params must be an object, not {other}"))),
        };
        // An Engine route, not a CEP method: its own door, with the automation's folders, hosts and models
        if method == "ingest" {
            return crate::ingest::run(&self.state, run, params).await;
        }
        if permissions::ROUTES.contains(&method) {
            return crate::routes::run(&self.state, run, method, params).await;
        }
        // CEP reads a relative path from the workspace, so `~/Notes` would become a folder named `~` there
        if method.starts_with("fs.") {
            for field in HOME_PATHS {
                if let Some(full) = params.get(field).and_then(Value::as_str).map(|text| {
                    let path = expand_home(text);
                    if path.is_absolute() { path } else { workspace.join(path) }
                }) {
                    params.insert(field.into(), Value::from(full.to_string_lossy()));
                }
            }
        }
        if crate::database::protected(method,&Value::Object(params.clone())) {
            return crate::database::execute(self,run,&Value::Object(params)).await;
        }
        if crate::http::protected(method, &Value::Object(params.clone())) {
            return crate::http::execute(self, run, &Value::Object(params)).await;
        }
        let mut outcome = self.invoke(&principal, method, params.clone(), None).await;
        // A call that needs the user's approval waits for it, then goes on with that approval
        if let Err(error) = &outcome {
            if error.code == code::APPROVAL_REQUIRED {
                let data = error.data.clone().unwrap_or(Value::Null);
                let id = data.get("approval_id").and_then(Value::as_str).unwrap_or_default().to_string();
                if !self.wait_for(&id, data.get("expires_at").and_then(Value::as_str)).await.is_some_and(|d| d.approved) {
                    return Err(AutomationError::new(Kind::ApprovalRejected, format!("the owner did not approve {method}")).with_details(data));
                }
                outcome = self.invoke(&principal, method, params, Some(id)).await;
            }
        }
        let result = outcome.map_err(|error| {
            // A folder that leads elsewhere since the run began is no longer granted; say so
            let places = || Places::of(&run.permissions, &run.permissions, &workspace).ask_again(&run.permissions);
            let roots = error.data.as_ref().is_some_and(|d| d["needs"] == "roots");
            let why = roots.then(places).flatten();
            let mut error = step_error(error);
            error.message.extend(why.map(|why| format!(". {why}")));
            error
        })?;
        // A method that runs as a task: wait for its result
        if let Some(task_id) = result.get("task").and_then(|t| t.get("task_id")).and_then(Value::as_str) {
            let tasks = &self.state.cep.shared().tasks;
            loop {
                match tasks.result(&principal.id, task_id, TASK_POLL_MS).await {
                    Err(error) if error.code == code::TIMEOUT => continue,
                    other => return other.map_err(step_error),
                }
            }
        }
        Ok(result)
    }

    async fn ask(&self, run: &RunInfo, request: AskRequest) -> Result<AskAnswer, AutomationError> {
        let mut messages = if request.messages.is_empty() {
            let user = match request.attachments.is_empty() {
                true => Value::String(request.user.clone()),
                false => crate::attachments::content(run, &request.attachments, &request.user).await?,
            };
            vec![json!({ "role": "system", "content": request.system }), json!({ "role": "user", "content": user })]
        } else {
            request.messages.clone()
        };
        crate::attachments::into_parts(run, &mut messages).await?;
        // Only the step's first request goes through its chat, which logs the step's message and
        // the answer; the requests after it (tool rounds, retries) are not chat messages, and
        // `end_chat` logs how the step ended
        let chat = request.session.clone().filter(|_| messages.len() == request.turn_start);
        let mut body = json!({
            "messages": messages,
            "stream": false,
            // A step gets only the tools it names (those Automation runs itself: they come back as
            // tool_calls), never the chat's own suggestions of installed tools
            "tool_search": false,
            "tool_choice": if request.tools.is_empty() { "none" } else { "auto" },
        });
        match &chat {
            // The step's chat keeps the exchange, as the App's chat does; it works in its own project
            Some(session) => body["session_id"] = json!(session),
            // A step without a chat keeps nothing in chat memory
            None => {
                body["temporary_chat"] = json!("lite");
                if let Some(project) = &run.project_id { body["project_id"] = json!(project); }
            }
        }
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools);
        }
        let fields = [
            ("model", request.model.clone().map(Value::from)),
            ("think_mode", request.think.clone().map(Value::from)),
            ("reasoning_effort", request.effort.clone().map(Value::from)),
            ("max_tokens", request.max_tokens.map(Value::from)),
            ("temperature", request.temperature.map(Value::from)),
            ("top_p", request.top_p.map(Value::from)),
            ("seed", request.seed.map(Value::from)),
            ("response_format", request.output_schema.clone().map(|schema| json!({ "type": "json_schema", "json_schema": { "name": "step_output", "schema": schema } }))),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                body[name] = value;
            }
        }
        let mut chat_request: cluaiz_api::handlers::chat::ExternalChatRequest = serde_json::from_value(body).map_err(|e| AutomationError::new(Kind::InvalidInput, format!("the ask request is not valid: {e}")))?;
        // The chat checks that this user may write to the session, as for any caller
        if chat.is_some() {
            chat_request.caller_user = Some(crate::chats::run_user(run));
        }
        let response = cluaiz_api::handlers::chat::chat_completions(State(self.state.clone()), Json(chat_request)).await;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), MAX_ANSWER_BYTES).await.map_err(|e| AutomationError::new(Kind::Model, format!("the answer could not be read: {e}")))?;
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if !status.is_success() {
            let error = &answer["error"];
            let message = error["message"].as_str().unwrap_or("the model did not answer").to_string();
            let kind = match (status.as_u16(), error["type"].as_str()) {
                (429, _) => Kind::RateLimit,
                (_, Some("provider_error")) => Kind::Provider,
                (400, _) => Kind::InvalidInput,
                (413, _) => Kind::Limit,
                _ => Kind::Model,
            };
            return Err(AutomationError::new(kind, message).with_details(json!({ "status": status.as_u16(), "type": error["type"] })));
        }
        let message = &answer["choices"][0]["message"];
        Ok(AskAnswer {
            text: message["content"].as_str().unwrap_or_default().to_string(),
            tool_calls: message["tool_calls"].as_array().cloned().unwrap_or_default(),
            thinking: message["reasoning_content"].as_str().map(String::from),
            model: answer["model"].as_str().unwrap_or_default().to_string(),
            prompt_tokens: answer["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: answer["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        })
    }

    async fn open_chat(&self, run: &RunInfo, name: &str) -> Result<ChatSession, AutomationError> {
        let (run, name) = (run.clone(), name.to_string());
        tokio::task::spawn_blocking(move || crate::chats::open(&run, &name)).await.map_err(|e| AutomationError::new(Kind::Unavailable, format!("the chat could not be opened: {e}")))?
    }

    async fn end_chat(&self, _run: &RunInfo, end: ChatEnd) -> Result<(), AutomationError> {
        tokio::task::spawn_blocking(move || crate::chats::end(end)).await.map_err(|e| AutomationError::new(Kind::Unavailable, format!("the chat could not be written: {e}")))?
    }

    async fn attachment_parts(&self, run: &RunInfo, sources: &[String], text: &str) -> Result<Option<Value>, AutomationError> {
        crate::attachments::content(run, sources, text).await.map(Some)
    }

    async fn approval(&self, run: &RunInfo, question: OwnerQuestion) -> Result<OwnerAnswer, AutomationError> {
        let approvals = &self.state.cep.shared().approvals;
        let digest = cluaiz_cep::approval::params_digest(&json!({ "run_id": run.run_id, "question": question.question, "target": question.target }));
        let shown = match &question.details {
            Value::Null => String::new(),
            details => format!(" — {}", crate::reach::short(details)),
        };
        let target = format!("{} ({}): {}{shown}", run.automation, run.run_id, question.question);
        let ttl = question.timeout_ms.map(Duration::from_millis);
        let approval = approvals.request_for(&format!("automation:{}", run.automation), "automations.run", digest, &target, ttl);
        let answer = self.wait_for(&approval.id, Some(&approval.expires_at)).await;
        Ok(OwnerAnswer { approved: answer.as_ref().map(|d| d.approved), note: answer.and_then(|d| d.feedback) })
    }

    fn catalog(&self) -> &dyn Catalog {
        &self.catalog
    }

    async fn emit(&self, run: &RunInfo, name: &str, data: Value, hops: u64) -> Result<u64, AutomationError> {
        Ok(crate::reach::emit(&self.state, run, name, data, hops))
    }

    fn events(&self) -> Option<tokio::sync::broadcast::Receiver<HostEvent>> {
        Some(crate::reach::events())
    }

    async fn wait_webhook(&self, run: &RunInfo, token: &str, timeout_ms: u64) -> Result<Option<Value>, AutomationError> {
        Ok(crate::reach::wait_webhook(&run.run_id, token, timeout_ms).await)
    }

    fn webhook_url(&self, run_id: &str, token: &str) -> Option<String> {
        Some(crate::reach::webhook_url(run_id, token))
    }

    async fn run_automation(&self, run: &RunInfo, call: AutomationCall) -> Result<Value, AutomationError> {
        crate::reach::run_automation(&self.state, run, call).await
    }

    async fn code(&self, run: &RunInfo, call: CodeCall) -> Result<Value, AutomationError> {
        crate::reach::code(run, call).await
    }
}
