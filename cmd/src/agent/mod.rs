//! `cluaiz agent`: a coding agent in the terminal. The model works in a folder with tools (read,
//! search, edit files, run commands): each answer that calls tools gets their results and goes on,
//! until it answers without a call. Tools are offered the way an API request's `tools` are (the
//! model's own template renders them, `<tool_call>` blocks come back), on the same loaded model and
//! settings as `cluaiz run`.

mod attachments;
mod commands;
mod completion;
mod display;
mod terminal;
mod terminal_state;
mod checkpoints;
mod automations;
mod instructions;
mod skills;
mod line_diff;
mod rules;
pub mod sessions;
pub mod tools;
mod validation;

use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use cluaiz_core::media::PreparedPart;
use cluaiz_core::ChatMessage;
use cluaiz_runtime::EngineHost;
use color_eyre::{eyre::eyre, Result};
use colored::Colorize;

use crate::chat::{print, ChatOptions, Session};
use crate::cli::args::{LoadArgs, SampleArgs, ThinkArgs};
use crate::cli::models::{self, Lookup};
use display::{Display, Event};
use tools::Tools;

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum)]
pub enum UiMode {
    #[default]
    Auto,
    Plain,
    Tui,
}

/// Calls one request may make before the agent stops and asks the user
const MAX_STEPS: usize = 40;

#[derive(clap::Args, Default)]
pub struct AgentArgs {
    /// Terminal interface: auto for interactive terminals, plain for scripts
    #[arg(long, value_enum, default_value = "auto")]
    pub ui: UiMode,
    /// Task to do, then exit (no task: chat; piped stdin is the task)
    #[arg(trailing_var_arg = true)]
    pub words: Vec<String>,
    /// Task to do, then exit
    #[arg(
        short = 'p',
        long = "prompt",
        value_name = "TEXT",
        conflicts_with = "words"
    )]
    pub prompt: Option<String>,
    /// Installed model id, path to a .gguf file, or a provider's model as <provider>/<model>
    /// (default: the active chat model)
    #[arg(short = 'm', long = "model", value_name = "MODEL")]
    pub model: Option<String>,
    /// Folder to work in (default: the current folder)
    #[arg(short = 'C', long = "dir", value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// Allow every file change and command without asking (destructive commands stay refused);
    /// the same as --mode full
    #[arg(short = 'y', long)]
    pub yes: bool,
    /// What runs without asking: ask (default), accept-edits (file changes run, commands ask),
    /// plan (read only: the model writes a plan) or full. Default: the project's .agents/settings.json
    #[arg(long, value_enum)]
    pub mode: Option<tools::Mode>,
    /// Keep chatting after doing the task
    #[arg(short = 'i', long)]
    pub interactive: bool,
    /// Load the model in this process even when `cluaiz serve` is running (default: use the server)
    #[arg(long)]
    pub local: bool,
    /// Go on with the last conversation in this folder
    #[arg(long = "continue", conflicts_with = "resume")]
    pub continue_last: bool,
    /// Go on with a saved conversation of this folder (its id: see /sessions)
    #[arg(long, value_name = "ID")]
    pub resume: Option<String>,
    /// Output of a task: text, json (one result object at the end) or stream-json (one JSON
    /// event per line, then the result)
    #[arg(long = "output-format", value_enum, default_value_t = OutputFormat::Text)]
    pub output_format: OutputFormat,
    /// Calls that run without asking, e.g. "read_file,run_command(git *),edit_file(src/*)"
    #[arg(long = "allowed-tools", value_name = "RULES")]
    pub allowed_tools: Vec<String>,
    /// Calls that are always refused, e.g. "run_command(git push*)"
    #[arg(long = "disallowed-tools", value_name = "RULES")]
    pub disallowed_tools: Vec<String>,
    /// Most tool calls for one request (default 40)
    #[arg(long = "max-steps", value_name = "N")]
    pub max_steps: Option<usize>,
    /// Added to the agent's system prompt (-sys)
    #[arg(long = "system-prompt", value_name = "TEXT")]
    pub system_prompt: Option<String>,
    /// Most tokens per answer (default: what the context leaves)
    #[arg(
        short = 'n',
        long = "n-predict",
        visible_alias = "predict",
        value_name = "N"
    )]
    pub n_predict: Option<usize>,
    #[command(flatten)]
    pub load: LoadArgs,
    #[command(flatten)]
    pub sample: SampleArgs,
    #[command(flatten)]
    pub think: ThinkArgs,
}

impl AgentArgs {
    pub fn screen_enabled(&self) -> bool {
        !matches!(self.ui, UiMode::Plain)
            && (self.interactive
                || self.prompt.is_none() && self.words.is_empty()
                || matches!(self.ui, UiMode::Tui))
            && cluaiz_terminal::terminal::is_interactive()
    }
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, Default, PartialEq)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
    StreamJson,
}

pub async fn execute(args: AgentArgs, verbose: bool) -> Result<()> {
    let headless = args.output_format != OutputFormat::Text;
    let screen_enabled = args.screen_enabled() && !headless;
    if matches!(args.ui, UiMode::Tui) && !screen_enabled {
        return Err(eyre!(
            "Interactive terminal required; use --ui plain for redirected output"
        ));
    }
    let name = match args.model.clone() {
        Some(name) => name,
        None => models::chat_model_or_choose()?,
    };
    let found = models::lookup(&name);
    // `<provider>/<model>`: a model of a provider in providers.json (an installed model of that name wins)
    let provider = match found {
        Lookup::Found(..) => None,
        _ => crate::chat::provider::find(&name),
    };
    let provider = match provider {
        Some(target) => Some(crate::cli::provider::with_context(target).await),
        None => None,
    };
    let (path, id) = match found {
        _ if provider.is_some() => Default::default(),
        Lookup::Found(path, id) => (path, id),
        _ => models::resolve_installed(&name)?,
    };
    let dir = match &args.dir {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    let dir = dunce(
        dir.canonicalize()
            .map_err(|e| eyre!("{}: {}", dir.display(), e))?,
    );

    let mut task = match (&args.prompt, args.words.is_empty()) {
        (Some(p), _) => Some(p.clone()),
        (None, false) => Some(args.words.join(" ")),
        _ => None,
    };
    if task.is_none() && !args.interactive && !io::stdin().is_terminal() {
        let mut piped = String::new();
        io::stdin().read_to_string(&mut piped)?;
        task = Some(piped.trim().to_string()).filter(|t| !t.is_empty());
    }
    let interactive = args.interactive || task.is_none();
    if headless && (interactive || task.is_none()) {
        return Err(eyre!("--output-format json / stream-json runs one task: give it (cluaiz agent -p \"...\" --output-format json)"));
    }

    let mut options = ChatOptions::new(&args.load, &args.sample, &args.think);
    options.max_tokens = args.n_predict;
    options.verbose = verbose;
    options.local = args.local;
    if !screen_enabled {
        crate::chat::install_interrupt_handler();
    }
    let session = match provider {
        Some(target) => Session::open_provider(Arc::new(EngineHost::new()), target, options),
        None => Session::open(Arc::new(EngineHost::new()), path, id, options).await?,
    };
    if (interactive || verbose) && !screen_enabled {
        print::plan(&session).await;
    } else if !screen_enabled {
        print::notes(&session);
    }

    // The system prompt is built once the project's agent files and the installed tools are known
    let mut agent = Agent {
        system: String::new(),
        extra: args.system_prompt.clone(),
        layout: Default::default(),
        tools: Tools::new(dir, args.yes),
        session,
        history: Vec::new(),
        display: Display::default(),
        session_id: sessions::new_id(),
        usage: None,
        compact_next: false,
        max_steps: args.max_steps.unwrap_or(MAX_STEPS).max(1),
        settings: Default::default(),
        last_message: None,
        steps: Vec::new(),
    };
    // The agent settings files (global, project, local), then this run's flags on top
    agent.tools.embedder = Some(if agent.session.remote.is_some() {
        tools::Embedder::Server
    } else {
        tools::Embedder::Local(agent.session.host.clone())
    });
    agent.settings = rules::Settings::load(Some(&cluaiz_core::EnvironmentManager::current().global_dir), agent.tools.root());
    let mut rules = rules::Rules::new(agent.tools.root());
    for layer in &agent.settings.layers {
        rules.add(&layer.label, &layer.settings.allow, &layer.settings.deny);
    }
    rules.add_flags("--allowed-tools", &args.allowed_tools, &[]);
    rules.add_flags("--disallowed-tools", &[], &args.disallowed_tools);
    agent.tools.rules = rules;
    // The mode: --yes / --mode, else the nearest agent settings file, else the App's global security mode
    match if args.yes { Some(tools::Mode::Full) } else { args.mode.or(agent.settings.mode()) } {
        Some(mode) => agent.tools.set_mode(mode),
        None => {
            let (mode, strict) = tools::Mode::from_global(&cluaiz_security::PermissionSchema::load().agent_security_mode);
            agent.tools.set_mode(mode);
            agent.tools.strict = strict;
        }
    }
    if headless {
        let display = Display::json(args.output_format == OutputFormat::StreamJson);
        agent.tools.set_display(display.clone());
        agent.display = display;
    }
    if args.continue_last || args.resume.is_some() {
        let saved = sessions::load(agent.tools.root(), args.resume.as_deref())
            .ok_or_else(|| eyre!("no saved conversation {}in this folder (see /sessions)", args.resume.as_deref().map(|id| format!("{id} ")).unwrap_or_default()))?;
        agent.history = sessions::history(&saved);
        agent.session_id = saved.id;
    }
    // This conversation's checkpoints, with those saved before it was closed
    agent.tools.checkpoints = checkpoints::Checkpoints::open(sessions::checkpoints_dir(agent.tools.root(), &agent.session_id));
    // The project's agent files, and the installed skills, plugins and MCP servers
    agent.tools.load_installed(agent.session.plan.context_window as usize).await;
    agent.rebuild_system();
    if screen_enabled {
        for note in agent.session.provider.iter().flat_map(|p| p.notes.clone()) {
            agent.display.emit(Event::Message("Provider".into(), note));
        }
    }
    if !screen_enabled {
        for problem in &agent.settings.problems {
            eprintln!("{} {problem}", "Agent settings:".yellow());
        }
    }
    if screen_enabled {
        return terminal::run(agent, task, interactive).await;
    }
    if interactive {
        eprintln!("{}", context_note(agent.session.plan.context_window, agent.session.provider.is_some()).dimmed());
        eprintln!("{} {}", "Working in".dimmed(), agent.tools.root().display());
        eprintln!("{}", "Type a task, /? for help, /bye to exit.".dimmed());
    }
    if headless {
        let task = task.unwrap_or_default();
        let outcome = agent.turn(&task).await;
        let code = agent.finish_headless(outcome, args.output_format);
        std::process::exit(code);
    }
    if let Some(task) = task {
        if interactive {
            println!("{} {}", ">>>".bold(), task);
        }
        agent.turn(&task).await?;
        if !interactive {
            return Ok(());
        }
        println!();
    }
    loop {
        let Some(input) = crate::chat::repl::read_message() else {
            println!();
            return Ok(());
        };
        let text = input.trim();
        if text.is_empty() {
            continue;
        }
        match agent.command(text) {
            Some(true) => return Ok(()),
            Some(false) => {}
            None => {
                if let Err(e) = agent.turn(text).await {
                    eprintln!("{} {}", "error:".red(), e);
                }
                println!();
            }
        }
    }
}

struct Agent {
    session: Session,
    tools: Tools,
    system: String,
    /// The AGENTS.md files in the system prompt (/memory)
    /// `--system-prompt`: added at the end of the system prompt for this run
    extra: Option<String>,
    /// The installed skills' instructions, in the system prompt
    /// What of the project's agent files went into the system prompt (/memory)
    layout: cluaiz_agents::workspace::WorkspacePrompt,
    history: Vec<ChatMessage<Vec<PreparedPart>>>,
    display: Display,
    /// The saved conversation this one writes to (`~/.cluaiz/sessions`)
    session_id: String,
    /// How full the context was after the last answer (tokens, context size)
    usage: Option<(usize, usize)>,
    /// Most tool calls for one request
    max_steps: usize,
    /// The Engine left out old messages to fit: compact before the next request
    compact_next: bool,
    /// The agent settings files that were read (/rules)
    settings: rules::Settings,
    /// The user's last message, for a short follow-up when matching the project's items
    last_message: Option<String>,
    /// The tool steps of the request in progress, logged in the session when it ends
    steps: Vec<sessions::Step>,
}

impl Agent {
    fn status(&self) -> String {
        format!(
            "{} · {} · {} · Think {}",
            match &self.session.provider {
                Some(provider) => format!("Provider {}", provider.target.provider),
                None => plan_note(&self.session.plan),
            },
            context_note(self.session.plan.context_window, self.session.provider.is_some()),
            if self.tools.strict {
                "Strict Approval"
            } else {
                self.tools.mode.label()
            },
            self.session
                .options
                .think
                .unwrap_or(cluaiz_core::Settings::current().optimization.think_mode)
                .name()
        )
    }

    /// Commands use the same implementation in both terminal modes.
    fn command(&mut self, text: &str) -> Option<bool> {
        let message = match text {
            "/bye" | "/exit" => return Some(true),
            "/?" | "/help" => commands::help(&commands::workflows(&self.tools.workspace)),
            "/theme" => {
                self.display.emit(Event::Themes);
                return Some(false);
            }
            "/clear" => {
                self.history.clear();
                self.tools.sent.clear();
                self.last_message = None;
                // The cleared conversation stays saved (with its checkpoints); the next request starts a new one
                self.session_id = sessions::new_id();
                self.tools.checkpoints = checkpoints::Checkpoints::open(sessions::checkpoints_dir(self.tools.root(), &self.session_id));
                "Conversation cleared.".into()
            }
            "/plan" if self.session.provider.is_some() => {
                crate::chat::provider::summary(&self.session.provider.as_ref().unwrap().target)
            }
            "/plan" => {
                let plan = &self.session.plan;
                format!("{}
context    {}", plan.summary(), plan.context_reason)
            }
            "/memory" => instructions::summary(
                &self.tools.workspace,
                &self.layout,
                Some(&cluaiz_core::EnvironmentManager::current().global_dir),
            ),
            "/init" => match instructions::init_target(&self.tools.workspace) {
                Err(already) => already,
                Ok(_) => return None,
            },
            "/skills" => self.tools.skills_summary(),
            "/rules" => self.settings.summary(&self.tools.rules),
            "/sessions" => {
                let saved = sessions::list(self.tools.root());
                if saved.is_empty() {
                    "No saved conversations in this folder yet.".into()
                } else {
                    let rows: Vec<String> = saved
                        .iter()
                        .take(15)
                        .map(|s| format!("{}  {}  {:>3} messages  {}{}", s.id, s.updated, s.messages.len(), s.title, if s.id == self.session_id { "  (this one)" } else { "" }))
                        .collect();
                    format!("{}\nGo on with one: cluaiz agent --resume <id>   (the last one: --continue)", rows.join("\n"))
                }
            }
            "/compact" => return None,
            _ if text.starts_with("/model ") => return None,
            _ if text.starts_with("/effort") => {
                let level = text.trim_start_matches("/effort").trim();
                match cluaiz_core::ThinkingBudget::parse(level) {
                    Ok(effort) => {
                        self.session.options.effort = Some(effort);
                        format!("Thinking effort: {level}.")
                    }
                    Err(_) => "Choose: /effort auto | low | medium | high | max (or a number of tokens)".into(),
                }
            }
            _ if text.starts_with("/mode") => {
                use clap::ValueEnum;
                let value = text.trim_start_matches("/mode").trim();
                // The App's three modes: saved globally, so the App and every agent use them too
                if matches!(value, "full_access" | "sandboxed" | "strict") {
                    let mut permissions = cluaiz_security::PermissionSchema::load();
                    permissions.agent_security_mode = value.to_owned();
                    let saved = permissions.save();
                    let (mode, strict) = tools::Mode::from_global(value);
                    self.tools.set_mode(mode);
                    self.tools.strict = strict;
                    self.display.emit(Event::Ready(self.status()));
                    return match saved {
                        Ok(()) => { self.display.emit(Event::Message("Agent".into(), format!("Security mode: {} (saved for the App and every agent).", self.status_mode()))); Some(false) }
                        Err(error) => { self.display.emit(Event::Message("Agent".into(), format!("Mode set for this session; not saved: {error}"))); Some(false) }
                    };
                }
                match tools::Mode::from_str(value, true) {
                    Ok(mode) => {
                        self.tools.set_mode(mode);
                        self.display.emit(Event::Ready(self.status()));
                        format!("Mode: {}.", mode.label())
                    }
                    Err(_) => format!("Mode now: {}. Choose: /mode full_access | sandboxed | strict (saved), or plan | accept-edits (this session)", self.status_mode()),
                }
            }
            "/undo" => {
                let root = self.tools.root().to_path_buf();
                let show = |path: &std::path::Path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/");
                match self.tools.checkpoints.undo(show) {
                    Ok(done) => {
                        // The model is told, so it does not build on the undone change
                        self.history.push(message("user", format!("(The user undid your last file changes. {done}. Read the files again before changing them.)")));
                        self.history.push(message("assistant", "Understood.".into()));
                        done
                    }
                    Err(nothing) => nothing,
                }
            }
            _ if text == "/rewind" || text.starts_with("/rewind ") => {
                let root = self.tools.root().to_path_buf();
                let show = |path: &std::path::Path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/");
                match text.trim_start_matches("/rewind").trim() {
                    "" => self.tools.checkpoints.list(show),
                    number => match number.parse::<usize>() {
                        Err(_) => "Use /rewind to list the checkpoints, /rewind <n> to go back to before request n.".into(),
                        Ok(number) => match self.tools.checkpoints.rewind(number, show) {
                            Ok((done, messages_before)) => {
                                // The conversation goes back to the same point as the files
                                self.history.truncate(messages_before);
                                if let Err(error) = sessions::save(&root, &self.session_id, &self.session.model_id, &self.history) {
                                    self.display.emit(Event::Message("Session".into(), format!("Not saved: {error}")));
                                }
                                format!("{done}. The conversation is back to before request {number}.")
                            }
                            Err(error) => error,
                        },
                    },
                }
            }
            "/diff" => diff(self.tools.root(), &self.tools.checkpoints.last_files()),
            _ if text == "/code" || text.starts_with("/code ") => {
                let target = text.trim_start_matches("/code").trim();
                open_in_vscode(self.tools.root(), target, &self.tools.checkpoints.last_files())
            }
            "/yes" => {
                self.tools.set_mode(tools::Mode::Full);
                "Changes and commands now run without asking (existing hard denials still apply)."
                    .into()
            }
            "/ask" => {
                self.tools.require_approval();
                "Each change and command asks first.".into()
            }
            "/strict" => {
                self.tools.require_approval();
                self.tools.strict = true;
                format!("Strict approvals: every built-in tool asks, including workspace reads.\n{}", cluaiz_agents::execution::os_sandbox::status_line())
            }
            "/permissions" => format!("Ask: workspace reads run; changes/commands ask.\nStrict: every built-in tool asks.\n/ask · /strict · /yes (session grants).\n{}", cluaiz_agents::execution::os_sandbox::status_line()),
            "/think" | "/think on" | "/think off" | "/think auto" => {
                use cluaiz_core::FeatureState;
                let current = self.session.options.think.unwrap_or(cluaiz_core::Settings::current().optimization.think_mode);
                let mode = match text { "/think on" => FeatureState::On, "/think off" => FeatureState::Off,
                    "/think auto" => FeatureState::Auto, _ if current == FeatureState::Off => FeatureState::On, _ => FeatureState::Off };
                self.session.options.think = Some(mode);
                format!("Thinking {} for the next request (subject to the selected model's capabilities).", mode.name())
            }
            // A project workflow runs as a request (turn_prepared)
            _ if self.workflow(text).is_some() => return None,
            _ if text.starts_with('/') => format!("Unknown command {text}; use /help"),
            _ => return None,
        };
        self.display.emit(Event::Message("Agent".into(), message));
        Some(false)
    }

    /// One request: answers and tool calls until an answer has no call.
    async fn turn(&mut self, text: &str) -> Result<()> {
        self.display.begin_turn();
        cluaiz_core::GLOBAL_CANCEL_SIGNAL.store(false, std::sync::atomic::Ordering::SeqCst);
        self.turn_prepared(text, Vec::new()).await
    }

    /// One request, then the conversation is saved (also after an error: what happened stays)
    async fn turn_prepared(&mut self, text: &str, parts: Vec<PreparedPart>) -> Result<()> {
        self.tools.checkpoints.begin(text, self.history.len());
        self.tools.calls.clear();
        self.steps.clear();
        let result = if text.trim() == "/compact" {
            self.compact().await
        } else if let Some((name, steps, arguments)) = self.workflow(text) {
            let request = cluaiz_core::prompts::render(
                "workflow.run",
                &[("name", &name), ("steps", &steps), ("arguments", if arguments.is_empty() { "nothing" } else { &arguments })],
            );
            self.request(&request, parts).await
        } else if text.trim() == "/init" {
            match instructions::init_target(&self.tools.workspace) {
                Err(already) => {
                    self.display.emit(Event::Message("Agent".into(), already));
                    Ok(())
                }
                Ok(target) => {
                    // As the model passes it to write_file: relative to the working folder when inside it
                    let path = target.strip_prefix(self.tools.root()).map(|p| p.display().to_string().replace('\\', "/")).unwrap_or_else(|_| cluaiz_api::cep::roots::display(&target));
                    let result = self.request(&cluaiz_core::prompts::render("agent.init", &[("path", &path)]), parts).await;
                    let made = instructions::make_folders(&self.tools.workspace.root);
                    if !made.is_empty() {
                        self.display.emit(Event::Message("Agent".into(), format!("Made the empty folders {} for rules, workflows, skills and memory.", made.join(", "))));
                    }
                    self.reload_instructions();
                    result
                }
            }
        } else if let Some(id) = text.trim().strip_prefix("/model ") {
            self.switch_model(id.trim()).await
        } else if let Some(command) = text.trim().strip_prefix('!') {
            self.user_command(command.trim()).await;
            Ok(())
        } else {
            let text = self.with_context(text);
            self.request(&text, parts).await
        };
        // What the request changed, one line; /undo puts it back
        let root = self.tools.root().to_path_buf();
        let show = |path: &std::path::Path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/");
        if let Some(changed) = self.tools.checkpoints.finish(show) {
            self.display.emit(Event::Message("Files".into(), format!("{changed}   (/undo puts them back, /diff shows them)")));
        }
        if !self.history.is_empty() {
            if let Err(error) = sessions::save(self.tools.root(), &self.session_id, &self.session.model_id, &self.history) {
                self.display.emit(Event::Message("Session".into(), format!("Not saved: {error}")));
            }
        }
        let steps = std::mem::take(&mut self.steps);
        sessions::record_steps(self.tools.root(), &self.session_id, &self.session.model_id, &steps);
        result
    }

    /// The headless result (json: one object with every event; stream-json: the last line) and the
    /// exit code: 0 done, 1 error, 2 a call was refused, 130 cancelled
    fn finish_headless(&mut self, outcome: Result<()>, format: OutputFormat) -> i32 {
        let answer = self
            .history
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .map(|m| m.content.iter().filter_map(|part| match part {
                PreparedPart::Text { text } => Some(cluaiz_core::tool_calls::split_calls(text).0),
                _ => None,
            }).collect::<String>())
            .unwrap_or_default();
        let root = self.tools.root().to_path_buf();
        let files: Vec<String> = self.tools.checkpoints.last_files().iter()
            .map(|path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/"))
            .collect();
        let cancelled = cluaiz_core::GLOBAL_CANCEL_SIGNAL.load(std::sync::atomic::Ordering::SeqCst) || self.display.interrupted();
        let (code, error) = match &outcome {
            Err(error) => (1, Some(format!("{error:#}"))),
            Ok(()) if cancelled => (130, None),
            Ok(()) if self.tools.refused => (2, None),
            Ok(()) => (0, None),
        };
        let mut result = serde_json::json!({
            "type": "result",
            "result": answer.trim(),
            "is_error": code == 1,
            "error": error,
            "refused_calls": self.tools.refused,
            "files_changed": files,
            "session_id": self.session_id,
            "model": self.session.model_id,
            "exit_code": code,
        });
        if format == OutputFormat::Json {
            result["events"] = serde_json::Value::Array(self.display.json_events());
        }
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{result}");
        let _ = out.flush();
        code
    }

    /// Remembers how full the context is and shows it in the footer
    fn note_usage(&mut self, report: &crate::chat::TurnReport) {
        if report.dropped > 0 {
            self.compact_next = true;
        }
        if let Some((used, size)) = report.context.filter(|(_, size)| *size > 0) {
            self.usage = Some((used, size));
            // As llama.cpp measured it: generation speed, and the time with the prompt read
            let speed = report.timings.as_ref().filter(|t| t.predicted_n > 0).map(|t| {
                format!("{:.1} tok/s · {:.1}s", t.predicted_per_second, (t.prompt_ms + t.predicted_ms) / 1000.0)
            });
            self.display.emit(Event::Context { used, size, speed });
        }
    }

    /// The mode as the App names it
    fn status_mode(&self) -> &'static str {
        if self.tools.strict { "Strict Approval" } else { self.tools.mode.label() }
    }

    /// `/model <id>`: the conversation goes on with another installed model
    async fn switch_model(&mut self, id: &str) -> Result<()> {
        let provider = match models::lookup(id) {
            Lookup::Found(..) => None,
            _ => crate::chat::provider::find(id),
        };
        let id = match provider {
            Some(target) => {
                let id = target.full_name();
                self.session.switch_provider(target);
                id
            }
            None => {
                let (path, id) = models::resolve_installed(id)?;
                self.display.emit(Event::Message("Model".into(), format!("Loading {id}…")));
                self.session.switch(path, id.clone()).await?;
                id
            }
        };
        self.usage = None;
        // Another model has another context: the project's files get another share
        self.rebuild_system();
        self.display.emit(Event::Message("Model".into(), format!("Now using {id}.")));
        self.display.emit(Event::Ready(self.status()));
        Ok(())
    }

    /// `!<command>`: the user runs a command in the folder (like Claude Code's shell mode); the
    /// output is shown and kept in the conversation, so the next request can use it
    async fn user_command(&mut self, command: &str) {
        if command.is_empty() {
            self.display.emit(Event::Message("Shell".into(), "Type a command after !, for example: !git status".into()));
            return;
        }
        let (ok, out) = self.tools.run_user_command(command).await;
        self.display.emit(Event::Shell { command: command.to_owned(), ok, output: out.clone() });
        self.history.push(message("user", format!("(I ran this command myself in the working folder.)\n$ {command}\n{}", tools::clip(&out))));
        self.history.push(message("assistant", "Noted.".into()));
    }

    /// `/<name> [what to add]` of a project workflow (`.agents/workflows/<name>.md`): its name, its
    /// steps and the added text. A built-in command of the same name wins.
    fn workflow(&self, text: &str) -> Option<(String, String, String)> {
        let command = text.trim().strip_prefix('/')?;
        let (name, arguments) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
        if name.is_empty() || commands::is_built_in(name) {
            return None;
        }
        let item = self.tools.workspace.find(name, Some(cluaiz_agents::workspace::Kind::Workflow))?;
        let steps = item.body().ok()?;
        Some((item.name.clone(), steps, arguments.trim().to_owned()))
    }

    /// The user's message with the project's items that fit it (`cluaiz_agents::workspace::matching`)
    /// in a `<context>` block before it: rules, workflows, skills and memory facts the model has
    /// not got yet, whole, within half the workspace's share of the context
    fn with_context(&mut self, text: &str) -> String {
        use cluaiz_agents::workspace::Placement;
        let previous = self.last_message.replace(text.to_owned());
        let skills = self.tools.workspace.matched_skills(text, previous.as_deref());
        self.tools.offer_installed(text, skills);
        let mut known = self.tools.sent.clone();
        for part in &self.layout.parts {
            // Whole in the system prompt, or a fact whose index line is the fact itself
            if part.placement == Placement::Whole || (part.kind == "memory" && part.placement == Placement::Index) {
                known.insert(format!("{}:{}", part.kind, part.name.to_ascii_lowercase()));
            }
        }
        let workspace = &self.tools.workspace;
        let items = workspace.matched(text, previous.as_deref(), &known);
        let names: Vec<String> = items.iter().map(|item| format!("{} ({})", item.name, item.kind.name())).collect();
        let budget = cluaiz_agents::workspace::budget_for(self.session.plan.context_window as usize) / 2;
        let Some((block, sent)) = workspace.context_block(&items, budget) else { return text.to_owned() };
        self.tools.sent.extend(sent);
        self.display.emit(Event::Message("Context".into(), format!("Added for this message: {}", names.join(", "))));
        format!("{block}\n\n{text}")
    }

    /// After `/init`: the AGENTS.md files are read again and replace the old ones in the prompt
    fn reload_instructions(&mut self) {
        let before = self.tools.workspace.instructions.len();
        self.tools.rescan_workspace();
        self.rebuild_system();
        if self.tools.workspace.instructions.len() != before {
            self.display.emit(Event::Message("Agent".into(), "AGENTS.md is in use now (see /memory).".into()));
        }
    }

    /// The system prompt from its parts: the agent's own instructions, the project's agent files
    /// within the share of the context they may use, the installed skills, `--system-prompt`
    fn rebuild_system(&mut self) {
        let dir = dunce(self.tools.root().to_path_buf());
        self.tools.memory_source = format!("cluaiz agent, model {}", self.session.model_id);
        let budget = cluaiz_agents::workspace::budget_for(self.session.plan.context_window as usize);
        self.layout = self.tools.workspace.prompt(budget);
        self.system = system_prompt(&dir, &self.layout.text, self.extra.as_deref());
    }

    /// `/compact`: the model writes a summary of the conversation, which then replaces it
    async fn compact(&mut self) -> Result<()> {
        if self.history.is_empty() {
            self.display.emit(Event::Message("Compact".into(), "Nothing to compact yet.".into()));
            return Ok(());
        }
        let before = self.history.len();
        // The conversation goes in as one text that fits: sent as messages, a history that no
        // longer fits loses its middle in the Engine and the model is left with nothing to summarize
        let size = self.usage.map_or(SMALL_CONTEXT as usize, |(_, size)| size);
        let messages = vec![
            message("system", cluaiz_core::prompts::text("agent.compact_system")),
            message(
                "user",
                format!(
                    "{}\n\n<conversation>\n{}\n</conversation>",
                    cluaiz_core::prompts::text("agent.compact"),
                    compact_transcript(&self.history, size * 3 / 2)
                ),
            ),
        ];
        let mut out = self.display.output(false);
        let (summary, report) = self.session.generate_prepared(messages, None, &mut *out).await?;
        if report.cancelled || summary.trim().is_empty() {
            return Err(eyre!("Compact stopped; the conversation is unchanged"));
        }
        self.history = vec![
            message("user", cluaiz_core::prompts::render("agent.compact_summary", &[("summary", summary.trim())])),
            message("assistant", cluaiz_core::prompts::text("agent.compact_ack")),
        ];
        self.usage = None;
        self.compact_next = false;
        // The summary does not carry the project items sent before
        self.tools.sent.clear();
        self.display.emit(Event::Usage("Context compacted".into()));
        self.display.emit(Event::Message("Compact".into(), format!("{before} messages replaced by this summary.")));
        Ok(())
    }

    async fn request(&mut self, text: &str, mut parts: Vec<PreparedPart>) -> Result<()> {
        if self.display.closing() {
            return Ok(());
        }
        // Like Claude Code: a nearly full context is compacted before the next request, so the
        // Engine does not have to drop the oldest messages unseen
        let full = self.usage.is_some_and(|(used, size)| size > 0 && used * 100 >= size * AUTO_COMPACT_PCT);
        if (full || self.compact_next) && self.history.len() >= 4 {
            let why = match self.usage {
                Some((used, size)) if full => format!("Context {}% full", used * 100 / size),
                _ => "The oldest messages no longer fit".to_owned(),
            };
            self.display.emit(Event::Message("Compact".into(), format!("{why}: summarizing the conversation before this request.")));
            if let Err(error) = self.compact().await {
                self.display.emit(Event::Message("Compact".into(), format!("{error}; going on without it.")));
            }
        }
        parts.insert(
            0,
            PreparedPart::Text {
                text: text.to_owned(),
            },
        );
        let user = ChatMessage {
            role: "user".into(),
            content: parts,
        };
        let retained = PreparedPart::request_bytes(&self.history)
            .map_err(|error| eyre!("{error:#}"))?
            .checked_add(
                PreparedPart::request_bytes(std::slice::from_ref(&user))
                    .map_err(|error| eyre!("{error:#}"))?,
            )
            .ok_or_else(|| eyre!("Chat attachment byte count overflow"))?;
        self.session
            .options
            .settings()?
            .media
            .limits
            .check_decoded_bytes(retained)?;
        self.history.push(user);
        // No measured context yet (first request, or just compacted): start the live footer from an
        // estimate (about 4 bytes a token); the answer's end replaces it with the measured one
        if self.usage.is_none() {
            let bytes = PreparedPart::request_bytes(&self.history).unwrap_or(0) as usize + self.system.len();
            self.display.emit(Event::Context { used: bytes / 4, size: self.session.plan.context_window as usize, speed: None });
        }
        let schemas = self.tools.all_schemas();
        self.tools.cancelled = false;
        let max_steps = self.max_steps;
        let mut turn = CliTurn { agent: self, schemas: &schemas, generated: false, final_answer: false };
        let ended = cluaiz_agents::turn::run(&mut turn, max_steps).await.map_err(|error| eyre!("{error:#}"))?;
        let generated = turn.generated;
        match ended {
            cluaiz_agents::turn::Ended::Answered(said) => self.history.push(message("assistant", said)),
            cluaiz_agents::turn::Ended::Stopped(_) if !generated => {
                return Err(eyre!("Request cancelled before generation"));
            }
            // A stopped generation was kept and announced in `generate`; a stopped call needs nothing
            cluaiz_agents::turn::Ended::Stopped(_) => {}
            // The terminal agent offers no client functions
            cluaiz_agents::turn::Ended::ClientCall { .. } => {}
            cluaiz_agents::turn::Ended::StepLimit => self.display.emit(Event::Message(
                "Stopped".into(),
                format!("Stopped after {} steps; say how to go on.", self.max_steps),
            )),
            cluaiz_agents::turn::Ended::Unusable { said, problem } => {
                if !said.trim().is_empty() {
                    self.history.push(message("assistant", said));
                }
                let tries = cluaiz_agents::turn::MOST_CORRECTIONS + 1;
                return Err(eyre!(match problem {
                    cluaiz_agents::turn::Unusable::UnreadableCall(_) => format!(
                        "The model's tool call could not be read, {tries} times in a row; nothing was run. This model may not handle tool calls well: try again, or another model."
                    ),
                    cluaiz_agents::turn::Unusable::NoAnswer => format!(
                        "The model gave no answer outside its thinking, {tries} times in a row. Try again, or another model."
                    ),
                }));
            }
        }
        Ok(())
    }

    /// Room in a full context: the oldest earlier request goes, else the oldest long tool result of
    /// this one is replaced by a note. False when nothing is left to take out.
    fn make_room(&mut self) -> bool {
        if let Some(next) = self.history.iter().skip(1).position(|m| m.role == "user") {
            self.history.drain(..next + 1);
            return true;
        }
        match self.history.iter_mut().find(|m| {
            m.role == "tool"
                && m.content
                    .iter()
                    .map(PreparedPart::retained_bytes)
                    .sum::<usize>()
                    > 200
        }) {
            Some(result) => {
                result.content = vec![PreparedPart::Text { text: "(This result was left out: the context was full. Run the tool again for less, e.g. a few lines.)".into() }];
                true
            }
            None => false,
        }
    }
}

/// The terminal agent's part of a turn (`cluaiz_agents::turn`): its message history, its file and
/// command tools, and the terminal display
struct CliTurn<'a> {
    agent: &'a mut Agent,
    schemas: &'a serde_json::Value,
    /// A generation started (a stop before it is "cancelled before generation")
    generated: bool,
    /// The next generation is the last one, without tools (`prepare_final_answer`)
    final_answer: bool,
}

impl cluaiz_agents::turn::Agent for CliTurn<'_> {
    async fn generate(&mut self, _step: usize) -> anyhow::Result<cluaiz_agents::turn::Generated> {
        use cluaiz_agents::turn::{Generated, ToolCall, Unusable};
        self.generated = true;
        let agent = &mut *self.agent;
        let (answer, report) = loop {
            let mut messages = Vec::with_capacity(agent.history.len() + 2);
            messages.push(message("system", agent.system.clone()));
            messages.extend(agent.history.iter().cloned());
            if self.final_answer {
                final_answer_note(&mut messages);
            }
            let schemas = (!self.final_answer).then_some(self.schemas);
            let mut out = agent.display.output(agent.session.options.show_thinking);
            match agent.session.generate_prepared(messages, schemas, &mut *out).await {
                Ok(done) => break done,
                Err(e) if e.to_string().contains("exceeds the available context") && agent.make_room() => {
                    agent.display.emit(Event::Message(
                        "Context".into(),
                        "Context full: the oldest part of the conversation was left out.".into(),
                    ));
                }
                Err(e) => return Err(anyhow::anyhow!("{e:#}")),
            }
        };
        if agent.session.options.verbose && !agent.display.screen_enabled() {
            print::stats(&report);
        }
        agent.note_usage(&report);
        let (input, output, ms) = report.timings.as_ref().map_or((0, 0, 0), |t| (t.prompt_n.max(0) as u64, t.predicted_n.max(0) as u64, (t.prompt_ms + t.predicted_ms) as u64));
        sessions::record_model_call(agent.tools.root(), &agent.session_id, &agent.session.model_id, agent.session.provider.is_none(), input, output, ms);
        if report.cancelled || agent.display.interrupted() {
            let said = answer.split(cluaiz_core::tool_calls::OPEN).next().unwrap_or_default().to_owned();
            agent.history.push(message("assistant", said.clone()));
            agent.display.emit(Event::Message("Stopped".into(), "Generation cancelled.".into()));
            return Ok(Generated::Stopped { said });
        }
        let (said, calls) = match validation::calls(&answer, report.stop) {
            Ok(found) => found,
            // Not run: the model is told what it wrote and asked again (cluaiz_agents::turn)
            Err(validation::Refused::Unreadable(call)) => {
                agent.display.emit(Event::Message("Tool call".into(), "The model's tool call could not be read; nothing ran, and the model is asked again.".into()));
                let said = answer.split(cluaiz_core::tool_calls::OPEN).next().unwrap_or_default().to_owned();
                return Ok(Generated::Unusable { said, problem: Unusable::UnreadableCall(call) });
            }
            Err(refused) => return Err(anyhow::anyhow!(refused.message())),
        };
        // Only thinking (or nothing): the user would see no answer
        if said.trim().is_empty() && calls.is_empty() && report.stop != "limit" {
            agent.display.emit(Event::Message("Answer".into(), "The model wrote no answer outside its thinking; it is asked again.".into()));
            return Ok(Generated::Unusable { said, problem: Unusable::NoAnswer });
        }
        let calls = calls
            .into_iter()
            .map(|call| ToolCall {
                // What the provider sent with the call (Gemini's thought signature) stays with it
                raw: cluaiz_core::tool_calls::canonical_call_with(&call.name, &call.arguments, call.provider_data.as_ref()),
                name: call.name,
                arguments: call.arguments,
            })
            .collect();
        Ok(Generated::Answer { said, calls })
    }

    async fn call(&mut self, call: &cluaiz_agents::turn::ToolCall) -> cluaiz_agents::turn::CallRun {
        let result = self.agent.tools.run(&call.name, &call.arguments).await;
        self.agent.steps.push(sessions::Step { name: call.name.clone(), call: call.raw.clone(), result: result.clone() });
        cluaiz_agents::turn::CallRun::Done(result)
    }

    fn record_answer(&mut self, said: &str, calls: &[cluaiz_agents::turn::ToolCall]) {
        // Kept in the Engine's form, as the API keeps a conversation with calls
        let mut kept = said.to_owned();
        for call in calls {
            kept.push('\n');
            kept.push_str(&call.raw);
        }
        self.agent.history.push(message("assistant", kept.trim().to_string()));
    }

    fn record_result(&mut self, _call: &cluaiz_agents::turn::ToolCall, result: &str) {
        self.agent.history.push(message("tool", result.to_owned()));
    }

    fn record_correction(&mut self, said: &str, note: &str) -> bool {
        // Roles keep alternating (some templates refuse two user messages in a row), and a
        // template drops an empty message: an answer with no text is kept as an ellipsis
        let said = said.trim();
        self.agent.history.push(message("assistant", if said.is_empty() { "…".to_owned() } else { said.to_owned() }));
        self.agent.history.push(message("user", note.to_owned()));
        true
    }

    fn prepare_final_answer(&mut self) -> bool {
        self.agent.display.emit(Event::Message(
            "Steps".into(),
            "Step or repeat limit reached: one last answer from the tool results so far, without tools.".into(),
        ));
        self.final_answer = true;
        true
    }

    fn stopped(&self) -> bool {
        let agent = &*self.agent;
        agent.display.closing()
            || agent.display.interrupted()
            || agent.tools.cancelled
            || cluaiz_core::GLOBAL_CANCEL_SIGNAL.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// The last answer at the step or repeat limit (`cluaiz_agents::turn::run`): the managed prompt
/// `agent.final_answer` as the last user message, as the API does (`ToolTurns::final_answer`). After a
/// user message (a correction) it joins that message: some templates refuse two user messages in a
/// row. It is not kept in the history; the answer is.
fn final_answer_note(messages: &mut Vec<ChatMessage<Vec<PreparedPart>>>) {
    let note = cluaiz_core::prompts::text("agent.final_answer");
    match messages.last_mut() {
        Some(last) if last.role == "user" => last.content.push(PreparedPart::Text { text: format!("\n\n{note}") }),
        _ => messages.push(message("user", note)),
    }
}

fn message(role: &str, text: String) -> ChatMessage<Vec<PreparedPart>> {
    ChatMessage {
        role: role.into(),
        content: vec![PreparedPart::Text { text }],
    }
}

/// `/code`: the folder in VS Code with the files the last request changed (their changes are in
/// its Source Control view); `/code <path>` opens that file or folder
fn open_in_vscode(root: &std::path::Path, target: &str, changed: &[PathBuf]) -> String {
    let paths: Vec<PathBuf> = if target.is_empty() {
        std::iter::once(root.to_path_buf()).chain(changed.iter().filter(|p| p.is_file()).cloned()).collect()
    } else {
        vec![root.join(target)]
    };
    if let Some(missing) = paths.iter().find(|path| !path.exists()) {
        return format!("Not found: {}", missing.display());
    }
    // `code` is a .cmd script on Windows, so it runs through cmd
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "code"]);
        command
    } else {
        std::process::Command::new("code")
    };
    let status = command
        .args(&paths)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match status {
        Ok(status) if status.success() => match paths.len() {
            1 => format!("Opened {} in VS Code.", paths[0].display()),
            n => format!("Opened the folder in VS Code with the {} changed files (Source Control shows the changes).", n - 1),
        },
        _ => "VS Code's `code` command was not found. In VS Code: Ctrl+Shift+P, \"Shell Command: Install 'code' command in PATH\" (on Windows the installer adds it), then open a new terminal.".into(),
    }
}

/// `git diff` of the files the last request changed (all changes when it changed none), or
/// `git status` when the folder is not a repository
fn diff(root: &std::path::Path, files: &[std::path::PathBuf]) -> String {
    let git = |args: &[&str], paths: &[std::path::PathBuf]| {
        std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .arg("--")
            .args(paths)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    };
    match git(&["diff", "--no-color", "--stat", "--patch"], files) {
        Some(text) if !text.is_empty() => text.chars().take(20_000).collect(),
        Some(_) => "No uncommitted changes in these files.".into(),
        None => "Not a git repository (or git is not installed): /undo still restores the last request's files.".into(),
    }
}

/// The share of the context after which the next request first compacts the conversation
const AUTO_COMPACT_PCT: usize = 80;

/// The history as `role: text` blocks within `budget` characters for the compact request: long
/// messages keep their start, and when it all does not fit the newest messages are kept
fn compact_transcript(history: &[ChatMessage<Vec<PreparedPart>>], budget: usize) -> String {
    const MESSAGE_CHARS: usize = 1500;
    let mut blocks = Vec::new();
    let mut used = 0;
    for entry in history.iter().rev() {
        let text: String = entry
            .content
            .iter()
            .map(|part| match part {
                PreparedPart::Text { text } => text.as_str(),
                PreparedPart::Image { .. } => "[image]",
                PreparedPart::Audio { .. } => "[audio]",
            })
            .collect::<Vec<_>>()
            .join("\n");
        let text = text.trim();
        let text = match text.char_indices().nth(MESSAGE_CHARS) {
            Some((cut, _)) => format!("{}… ({} more characters)", &text[..cut], text.len() - cut),
            None => text.to_owned(),
        };
        let block = format!("{}: {text}", entry.role);
        if used + block.len() > budget && !blocks.is_empty() {
            blocks.push("(earlier messages left out)".to_owned());
            break;
        }
        used += block.len();
        blocks.push(block);
    }
    blocks.reverse();
    blocks.join("\n\n")
}

/// Below this context a written file or a long tool result often does not fit
const SMALL_CONTEXT: u32 = 8192;

/// Where the model runs, in one line for the header ("Full GPU · 36/36 blocks on GPU"); /plan has all
fn plan_note(plan: &cluaiz_plan::ExecutionPlan) -> String {
    let (gpu, _) = plan.block_split();
    format!("{} · {gpu}/{} blocks on GPU", plan.placement_label(), plan.total_layers)
}

/// "Context N", with what to do when N is too small for agent work
fn context_note(tokens: u32, provider: bool) -> String {
    // A provider sets its own context: the advice about this computer does not apply
    if tokens < SMALL_CONTEXT && !provider {
        format!("Context {tokens} (small: long files will not fit; close other model processes or start with -c 16384)")
    } else {
        format!("Context {tokens}")
    }
}

fn system_prompt(dir: &std::path::Path, workspace: &str, extra: Option<&str>) -> String {
    let shell = if cfg!(windows) { "PowerShell" } else { "sh" };
    // The agent's own instructions: managed prompt `agent.system` (cluaiz_core::prompts)
    let mut prompt = cluaiz_core::prompts::render(
        "agent.system",
        &[
            ("folder", &dir.display().to_string()),
            ("os", std::env::consts::OS),
            ("arch", std::env::consts::ARCH),
            ("shell", shell),
        ],
    );
    // The project's AGENTS.md files, rules and index, with the skills (cluaiz_agents::workspace)
    if !workspace.trim().is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(workspace.trim());
    }
    if let Some(extra) = extra.filter(|e| !e.trim().is_empty()) {
        prompt.push_str(&format!("\n\n{}", extra.trim()));
    }
    prompt
}

/// A canonical Windows path without the `\\?\` prefix (shown to the model and the user)
fn dunce(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(test)]
mod context_tests {
    use super::context_note;

    #[test]
    fn a_small_context_says_what_to_do() {
        assert_eq!(context_note(16384, false), "Context 16384");
        assert_eq!(context_note(4096, true), "Context 4096");
        assert!(context_note(4096, false).contains("-c 16384"));
    }

    #[test]
    fn the_compact_request_carries_the_conversation_that_fits() {
        use super::{compact_transcript, message};
        let history = vec![
            message("user", "read the readme".into()),
            message("tool", "x".repeat(5000)),
            message("assistant", "Cluaiz is a local AI engine.".into()),
        ];
        let all = compact_transcript(&history, 10_000);
        assert!(all.starts_with("user: read the readme"));
        assert!(all.contains("(3500 more characters)"));
        assert!(all.ends_with("assistant: Cluaiz is a local AI engine."));
        let newest = compact_transcript(&history, 1000);
        assert!(newest.starts_with("(earlier messages left out)"));
        assert!(newest.ends_with("local AI engine."));
    }
}
