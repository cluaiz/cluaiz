//! The only way out of Automation: what a run asks of the Engine. The Engine side implements
//! [`StepHost`] with the Engine's public doors (CEP methods, the chat pipeline), so every step is
//! checked by the Engine's scopes, folders and approvals and written to its audit log.

use crate::error::AutomationError;
use async_trait::async_trait;
use serde_json::Value;

/// Which run is asking, and what it may do
#[derive(Debug, Clone)]
pub struct RunInfo {
    pub automation: String,
    pub project: String,
    pub project_id: Option<String>,
    pub run_id: String,
    /// The user it acts for: who saved the automation. None: not known
    pub user: Option<String>,
    /// The automation's `permissions` (as confirmed by the user)
    pub permissions: Value,
    /// The folder of the automation's file, when known
    pub folder: Option<std::path::PathBuf>,
    /// The run's own files: what a file reference names, which its steps may read without a granted folder
    pub files: Option<std::path::PathBuf>,
}

/// What Automation knows about something a step can run
#[derive(Debug, Clone, Default)]
pub struct NodeInfo {
    /// What it does, in its own words (an agent's model reads it)
    pub description: Option<String>,
    /// Its input schema, when it has one
    pub input_schema: Option<Value>,
    /// The CEP scope a method needs: read, write, exec or admin
    pub scope: Option<String>,
    /// Reads only: it runs for real in a dry run
    pub read_only: bool,
    /// Reaches the network (a missing `retry` is a warning)
    pub network: bool,
    /// Sends something people receive (mail, posts, payments): `x-cluaiz-sends`
    pub sends: bool,
    /// Counts as reading private data even when it reaches the network: an MCP function known only
    /// from its package's `expose` (`x-cluaiz-declared`), whose effects are not known yet
    pub private: bool,
    /// Runs as a task; its result is waited for
    pub task: bool,
}

/// What is installed and callable here; validation reads it to name unknown nodes
pub trait Catalog: Send + Sync {
    /// `mcp:<server>/<tool>`, `plugin:<name>[/<fn>]`, `skill:<name>`
    fn tool(&self, name: &str) -> Option<NodeInfo>;
    /// A CEP method
    fn method(&self, name: &str) -> Option<NodeInfo>;
    /// Every tool and method name, for suggestions
    fn names(&self) -> Vec<String>;
    /// `Some(false)` when the model is known not to be installed; `None` when it cannot be told
    fn model_installed(&self, model: &str) -> Option<bool>;
}

/// No catalog: nodes are not checked (checks without an Engine, tests)
pub struct NoCatalog;

impl Catalog for NoCatalog {
    fn tool(&self, _: &str) -> Option<NodeInfo> {
        None
    }
    fn method(&self, _: &str) -> Option<NodeInfo> {
        None
    }
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    fn model_installed(&self, _: &str) -> Option<bool> {
        None
    }
}

/// One `ask` request, as the chat pipeline receives it. Model steps send the whole conversation in
/// `messages` (OpenAI chat messages) and their tools in `tools`; a step without either sends
/// `system` and `user`. The step's own user message may carry `attachments` (paths and data URIs;
/// in `messages`, a field of that message): the host sends them as the chat's content parts.
#[derive(Debug, Clone, Default)]
pub struct AskRequest {
    pub model: Option<String>,
    pub system: String,
    pub user: String,
    /// Files, images or sounds sent with `user`: paths and data URIs
    pub attachments: Vec<String>,
    /// When not empty, the conversation to send instead of `system` and `user`
    pub messages: Vec<Value>,
    /// The chat this exchange is kept in ([`StepHost::open_chat`]); `None`: nothing is kept
    pub session: Option<String>,
    /// With `session`: the number of messages of the step's first request (the chat so far and
    /// the step's message). Only that request goes through the chat, which logs the step's
    /// message and its answer; the requests after it (tool rounds, retries) are not chat messages,
    /// and [`StepHost::end_chat`] logs how the step ended
    pub turn_start: usize,
    /// OpenAI function tools the model may call; its calls come back in `tool_calls`
    pub tools: Vec<Value>,
    /// `response_format` with this schema
    pub output_schema: Option<Value>,
    pub think: Option<String>,
    pub effort: Option<String>,
    pub max_tokens: Option<u64>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub seed: Option<i64>,
}

/// A chat a model step works in (`session`)
#[derive(Debug, Clone, Default)]
pub struct ChatSession {
    /// The chat's session id
    pub id: String,
    /// The chat's messages so far, oldest first (OpenAI chat messages)
    pub history: Vec<Value>,
    /// Made for this automation now
    pub new: bool,
}

/// How a model step that works in a chat ended ([`StepHost::end_chat`])
#[derive(Debug, Clone, Default)]
pub struct ChatEnd {
    pub session: String,
    /// The position of the step's answer in the chat ([`AskRequest::turn_start`])
    pub position: usize,
    /// The messages after the first request: tool calls and results, retries
    pub rounds: Vec<Value>,
    /// The final answer; `None` when the step failed
    pub answer: Option<String>,
    pub model: String,
}

#[derive(Debug, Clone, Default)]
pub struct AskAnswer {
    pub text: String,
    /// OpenAI `tool_calls` of the answer: `{ id, function: { name, arguments } }`
    pub tool_calls: Vec<Value>,
    pub thinking: Option<String>,
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// A yes-or-no question to the user (`approve`, `approve_before`)
#[derive(Debug, Clone, Default)]
pub struct OwnerQuestion {
    pub question: String,
    /// Where in the automation it is asked (for the user's list)
    pub target: String,
    /// What the user should see to decide
    pub details: Value,
    /// How long the question stays open; `None` is the Engine's usual time
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnerAnswer {
    /// `None`: no answer in time
    pub approved: Option<bool>,
    pub note: Option<String>,
}

/// Something that happened: an Engine event, or an automation's `emit`
#[derive(Debug, Clone)]
pub struct HostEvent {
    pub name: String,
    pub data: Value,
    /// `{ automation, run_id }` for an `emit`; `null` for an Engine event
    pub from: Value,
}

/// A `run` step: another automation
#[derive(Debug, Clone)]
pub struct AutomationCall {
    /// Explicit registered destination; None keeps the current project
    pub project: Option<String>,
    pub name: String,
    pub inputs: Value,
    /// Wait for its outputs, or only start it
    pub wait: bool,
    /// `{ automation, project, run_id, depth }` of the run that asks
    pub parent: Value,
    /// The other run has no side effects either
    pub dry_run: bool,
}

/// A `code` step: a WebAssembly module
#[derive(Debug, Clone)]
pub struct CodeCall {
    /// A `.wasm` file next to the automation file, or `plugin:<name>`
    pub module: String,
    pub function: String,
    pub input: Value,
    pub memory_bytes: u64,
    pub fuel: u64,
    /// Hosts `http_fetch` may reach (`permissions.network`)
    pub network: Vec<String>,
}

#[async_trait]
pub trait StepHost: Send + Sync {
    /// Recheck a nested run before each step, including after resume.
    async fn check_run(&self, _run: &RunInfo, _parent: &Value) -> Result<(), AutomationError> { Ok(()) }

    /// Runs a CEP method as the run's principal. A method that runs as a task is waited for and
    /// its result returned.
    async fn call(&self, run: &RunInfo, method: &str, params: Value) -> Result<Value, AutomationError>;

    /// One answer from a model through the chat pipeline (installed or a provider's)
    async fn ask(&self, run: &RunInfo, request: AskRequest) -> Result<AskAnswer, AutomationError>;

    /// The chat a model step names in `session`: a chat the run's user may write to, as it is, or
    /// the chat this automation made for that name earlier; else a new chat linked to the automation
    async fn open_chat(&self, _run: &RunInfo, _name: &str) -> Result<ChatSession, AutomationError> {
        Err(AutomationError::new(crate::Kind::Unavailable, "chats cannot be opened here"))
    }

    /// The end of a step that worked in a chat and asked more than once: its tool steps and final
    /// answer replace the first answer, so the chat keeps one exchange per step; a failed step
    /// leaves no empty answer behind
    async fn end_chat(&self, _run: &RunInfo, _end: ChatEnd) -> Result<(), AutomationError> {
        Ok(())
    }

    /// A step's attachments, read once, as the content parts of its message with `text` last;
    /// `None` leaves them as paths for [`StepHost::ask`] to read
    async fn attachment_parts(&self, _run: &RunInfo, _sources: &[String], _text: &str) -> Result<Option<Value>, AutomationError> {
        Ok(None)
    }

    /// A question to the user, as an approval
    async fn approval(&self, run: &RunInfo, question: OwnerQuestion) -> Result<OwnerAnswer, AutomationError>;

    /// A yes-or-no question with the Engine's usual time: `false` is a no or no answer
    async fn ask_owner(&self, run: &RunInfo, question: &str, target: &str) -> Result<bool, AutomationError> {
        let asked = OwnerQuestion { question: question.to_string(), target: target.to_string(), ..Default::default() };
        Ok(self.approval(run, asked).await?.approved == Some(true))
    }

    fn catalog(&self) -> &dyn Catalog;

    /// Sends an event to other automations and to waiting runs; how many automations listen for it. `hops` is
    /// how many events led to this one (an automation started by an event that sends another…).
    async fn emit(&self, _run: &RunInfo, _name: &str, _data: Value, _hops: u64) -> Result<u64, AutomationError> {
        Err(AutomationError::new(crate::Kind::Unavailable, "events cannot be sent here"))
    }

    /// Events from now on, for `wait` with `event`
    fn events(&self) -> Option<tokio::sync::broadcast::Receiver<HostEvent>> {
        None
    }

    /// Waits for a request to the run's own address (`run.webhook_url`); `None` after `timeout_ms`
    async fn wait_webhook(&self, _run: &RunInfo, _token: &str, _timeout_ms: u64) -> Result<Option<Value>, AutomationError> {
        Err(AutomationError::new(crate::Kind::Unavailable, "run addresses are not served here"))
    }

    /// The run's own address, when the host serves one
    fn webhook_url(&self, _run_id: &str, _token: &str) -> Option<String> {
        None
    }

    /// Runs another automation; its outputs (or `{ run_id }` when not waiting)
    async fn run_automation(&self, _run: &RunInfo, _call: AutomationCall) -> Result<Value, AutomationError> {
        Err(AutomationError::new(crate::Kind::Unavailable, "other automations cannot be run here"))
    }

    /// Runs a WebAssembly module's function with JSON in and out
    async fn code(&self, _run: &RunInfo, _call: CodeCall) -> Result<Value, AutomationError> {
        Err(AutomationError::new(crate::Kind::Unavailable, "WebAssembly cannot be run here"))
    }
}
