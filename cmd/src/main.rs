//! `cluaiz`: run, serve and manage local models. The agent uses an interactive terminal interface
//! when available; redirected tasks retain plain output and the existing loading/sampling flags.

use std::io::IsTerminal;

use clap::{Parser, Subcommand};
use color_eyre::Result;
use colored::Colorize;

mod agent;
mod chat;
mod cli;
mod core;
mod ui;

use crate::core::bootstrapper::Bootstrapper;

#[derive(Parser)]
#[command(name = "cluaiz", bin_name = "cluaiz", about = "Run and serve local AI models", version = cluaiz_core::VERSION_SHOWN)]
pub struct Cli {
    /// Engine logs on stderr: -v info (with the full plan), -vv debug. The log file always has them.
    /// `cluaiz -v` alone prints the version.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    /// No command on a terminal: the agent in the current folder (with the active chat model)
    #[command(subcommand)]
    command: Option<CliCommand>,
}

/// The forms of a model id and what `pull` does with each (shown by `-h` and `--help`)
const PULL_HELP: &str = "\
Examples:
  cluaiz pull qwen3:8b                              a Cluaiz catalogue id
  cluaiz pull unsloth/Qwen3.5-4B-GGUF               a Hugging Face repository
  cluaiz pull unsloth/Qwen3.5-4B-GGUF:Q4_K_M        one quantization of it
  cluaiz pull hf://unsloth/Qwen3.5-4B-GGUF          an hf:// or https://huggingface.co URL

In a terminal it asks which variant when a repository has several, then asks to go on.
With CLUAIZ_NONINTERACTIVE set, or in a script or pipe, it asks nothing (Q4_K_M, else the smallest).
A stopped download continues from where it stopped when you pull again.
The model goes to ~/.cluaiz/models; `cluaiz list` shows it, `cluaiz run <id>` chats with it.";

#[derive(Subcommand)]
enum CliCommand {
    /// Chat with a model, or answer one prompt (`cluaiz run <model> "<prompt>"`)
    Run(cli::run::RunArgs),
    /// Coding agent in this folder: reads, searches and edits files, runs commands (asks first)
    Agent(agent::AgentArgs),
    /// Show a model's details and the plan it would get on this machine
    Show(cli::show::ShowArgs),
    /// List installed models
    #[command(visible_alias = "ls")]
    List,
    /// Download and register a model into the local vault.
    #[command(alias = "install", alias = "i", after_help = PULL_HELP)]
    Pull {
        /// A catalogue id, or a Hugging Face repository owner/name, optionally with :QUANT
        model_id: String,
    },
    /// Remove a model from the local vault.
    #[command(alias = "remove", alias = "delete")]
    Rm {
        /// Model ID to remove
        model_id: String,
    },
    /// Put a backup made by CEP `system.backup` back into this home (the server must be stopped)
    Restore {
        /// The backup zip
        file: String,
    },
    /// Show the model the running server has loaded
    Ps,
    /// Update or uninstall Cluaiz itself (`cluaiz self update`, `cluaiz self uninstall`)
    #[command(name = "self")]
    SelfCmd {
        #[command(subcommand)]
        command: cli::self_cmd::SelfCommand,
    },
    /// MCP server over stdio for MCP clients (Claude Desktop, Cursor), backed by the running server
    McpServer,
    /// Start the API server
    Serve {
        /// Serve through this explicit local named pipe / Unix socket instead of TCP.
        #[arg(long)]
        native_endpoint: Option<String>,
    },
    /// Measure prompt and generation speed (llama-bench)
    Bench(cli::bench::BenchArgs),
    /// View and change engine settings (settings.json)
    Config {
        #[command(subcommand)]
        command: cli::config_cmd::ConfigCommand,
    },
    /// Show the hardware the planner sees
    Status,
    /// Re-scan the hardware (after a hardware or driver change)
    Calibrate,
    /// Choose the default chat / vector model
    Model {
        #[command(subcommand)]
        command: ModelCommand,
    },
    /// View and change engine permissions (permission.json)
    Permission {
        #[command(subcommand)]
        command: Option<PermissionCommand>,
    },
    /// Automations of the current project: steps that run with your tools, models and the Engine's methods
    Automation {
        #[command(subcommand)]
        command: cli::automation::AutomationCommand,
    },
    /// Model providers (OpenAI-compatible APIs): their models are used as `<provider>/<model>`
    Provider {
        #[command(subcommand)]
        command: cli::provider::ProviderCommand,
    },
    /// Manage API access tokens
    Token {
        #[command(subcommand)]
        command: TokenCommand,
    },
    /// Manage skills
    Skill {
        #[command(subcommand)]
        command: ComponentCommand,
    },
    /// Manage plugins
    Plugin {
        #[command(subcommand)]
        command: ComponentCommand,
    },
    /// Manage Model Context Protocol (MCP) integrations
    Mcp {
        #[command(subcommand)]
        command: ComponentCommand,
    },
    /// Ingest a document for semantic chunking and RAG
    Ingest {
        /// The file path to ingest
        file_path: String,
    },
    /// Manage temporary storage and media of the running server
    #[command(alias = "store")]
    Storage(cli::storage::StorageCli),
    /// Sync compiled development artifacts (engines, drivers) to ~/.cluaiz manually.
    /// For Engine developers only, so not in the help (docs/reference/terminal-commands.md).
    #[command(hide = true)]
    DevSync {
        /// Target to sync (all, core, driver)
        #[arg(default_value = "all")]
        target: String,

        /// Specific driver name if target is 'driver' (e.g., llama, onnx)
        driver_name: Option<String>,

        /// Profile to sync (debug or release). Defaults to release.
        #[arg(long, default_value = "release")]
        profile: String,
    },
}

#[derive(Subcommand)]
pub enum PermissionCommand {
    /// Usage telemetry in chat responses: on or off
    Telemetry { status: String },
    /// Load the chat model on first use instead of at server start: on or off
    LazyLoad { status: String },
    /// API server port
    Port { number: u16 },
    /// OS sandbox for agent commands and tools: auto, required or off
    OsSandbox { mode: String },
}

#[derive(Subcommand)]
pub enum TokenCommand {
    /// Show active API token from permission.json
    Show {
        /// Show all configured API tokens in full plaintext
        #[arg(short, long)]
        all: bool,
    },
    /// Create a new API access token; it acts as its own user u_token_<name>
    Create {
        /// The key's name (1 to 40 letters, digits, - or _); default: the first free key<N>
        #[arg(long)]
        name: Option<String>,
    },
    /// List all configured API tokens
    #[command(alias = "ls")]
    List,
    /// Remove an API access token
    #[command(alias = "rm")]
    Remove {
        /// The token, its name, its position or its masked form
        token: String,
    },
}

#[derive(Subcommand)]
pub enum ModelCommand {
    /// Set active chat model
    SetChat { model_id: String },
    /// Set active vector model
    SetVector { model_id: String },
}

#[derive(Subcommand)]
pub enum ComponentCommand {
    /// Install a component from the cluaiz-tools registry
    #[command(alias = "i")]
    Install {
        /// Name of the component to install (e.g., 'cluaiz-search' or 'cluaiz-search@0.1.0')
        component_name: String,
        /// Say yes to every question: dependencies and permissions
        #[arg(long)]
        yes: bool,
        /// Install only what is required; leave recommended dependencies out
        #[arg(long)]
        no_recommended: bool,
    },
    /// Add an MCP server by its address (`cluaiz mcp add <name> --url <url>`), without a download
    Add {
        /// Name to give the server (one folder name)
        name: String,
        /// The server's MCP endpoint, http:// or https:// (Streamable HTTP)
        #[arg(long)]
        url: String,
        /// A header to send, `"Name: value"`; repeat for more. Write a secret as `${NAME}` (for example
        /// "Authorization: Bearer ${TOKEN}") and save its value with `cluaiz mcp config <name> NAME`
        #[arg(long = "header")]
        header: Vec<String>,
    },
    /// Show a component's permissions, or switch one on or off
    Permission {
        /// Component id
        component_id: String,
        /// Permission type, as the tool lists it: network, files, programs, system, location, media, clipboard, notifications, native, engine
        permission: Option<String>,
        /// on or off
        state: Option<String>,
    },
    /// List all locally installed components
    #[command(alias = "ls")]
    List,
    /// Manage Global Dual-Cache Artifacts
    Cache {
        #[command(subcommand)]
        command: ComponentCacheCommand,
    },
    /// Remove an installed component
    #[command(alias = "rm")]
    Remove {
        component_name: String,
    },
    /// View or change a component's settings (asks for missing values)
    Config {
        /// Component id
        component_id: Option<String>,
        /// Setting name
        key: Option<String>,
        /// New value
        value: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum ComponentCacheCommand {
    /// List all active and orphaned dual-caches
    Ls,
    /// Clear caches
    Clear {
        /// The cache ID to target (optional)
        component_id: Option<String>,

        /// Clear all caches globally
        #[arg(long)]
        all: bool,

        /// Force deletion even if active
        #[arg(short = 'f', long)]
        force: bool,
    },
}

/// Log file in the local Cluaiz folder; appended (a CLI call never wipes a running server's log),
/// started over once it passes 20 MiB.
fn open_log_file() -> Option<std::fs::File> {
    let path = cluaiz_core::EnvironmentManager::current().local_dir.join("cluaiz_Core.log");
    if std::fs::metadata(&path).map(|m| m.len() > 20 * 1024 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

/// The console level asked for in CLUAIZ_LOG_LEVEL; an unknown value is ignored with a note on stderr
fn console_level_from_env() -> Option<tracing_subscriber::filter::LevelFilter> {
    use tracing_subscriber::filter::LevelFilter;
    let value = std::env::var("CLUAIZ_LOG_LEVEL").ok()?;
    let level = match value.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => LevelFilter::OFF,
        "error" => LevelFilter::ERROR,
        "warn" | "warning" => LevelFilter::WARN,
        "info" => LevelFilter::INFO,
        "debug" => LevelFilter::DEBUG,
        "trace" => LevelFilter::TRACE,
        _ => {
            eprintln!("CLUAIZ_LOG_LEVEL={value} is not one of off, error, warn, info, debug, trace; ignored");
            return None;
        }
    };
    Some(level)
}

/// Engine logs (tracing) go to the log file, and to stderr with -v / for `serve`. stdout stays the
/// command's own output.
fn init_logging(verbose: u8, serving: bool, screen: bool) {
    use tracing_subscriber::{filter::{LevelFilter, Targets}, prelude::*};
    let console = if screen { LevelFilter::OFF } else { match (verbose, serving) {
        (0, false) => LevelFilter::OFF,
        (0, true) | (1, _) => LevelFilter::INFO,
        _ => LevelFilter::DEBUG,
    } };
    // CLUAIZ_LOG_LEVEL (off, error, warn, info, debug) sets the console level, e.g. a quieter `serve`
    // (like llama-server's --log-verbosity); the log file keeps its level. -v / -vv still raise it.
    let console = match (screen, verbose, console_level_from_env()) {
        (false, 0, Some(level)) => level,
        _ => console,
    };
    crate::ui::spinner::logs_on_stderr(console != LevelFilter::OFF);
    let file_level = if verbose >= 2 { LevelFilter::DEBUG } else { LevelFilter::INFO };
    // ONNX Runtime reports every memory-arena step at INFO; below -vv only its warnings are kept
    let ort_level = if verbose >= 2 { LevelFilter::DEBUG } else { LevelFilter::WARN };
    let levels = |level: LevelFilter| Targets::new().with_default(level).with_target("ort", ort_level.min(level));
    let file_layer = open_log_file().map(|f| {
        tracing_subscriber::fmt::layer().with_writer(std::sync::Mutex::new(f)).with_ansi(false).with_filter(levels(file_level))
    });
    let console_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_target(false)
        .with_filter(levels(console));
    let _ = tracing_subscriber::registry().with(file_layer).with(console_layer).try_init();
}

fn on_off(value: &str) -> Result<bool> {
    match value.to_lowercase().as_str() {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(color_eyre::eyre::eyre!("'{}': use on or off", value)),
    }
}

/// Prints the error the way every command reports one, and exits with status 1.
fn fail(context: &str, error: impl std::fmt::Display) -> ! {
    eprintln!("{} {}: {}", "error:".red().bold(), context, error);
    std::process::exit(1);
}

/// A build run from outside the install folder while an installed copy exists: one dim line, so
/// the user knows which binary answered
fn ghost_note() {
    let Ok(current) = std::env::current_exe() else { return };
    let bin = cluaiz_core::EnvironmentManager::current().local_dir.join("bin");
    // Only when an installed copy exists too: a binary installed elsewhere on purpose
    // (CLUAIZ_INSTALL_DIR) is not a stray build
    if !current.starts_with(&bin) && bin.join(current.file_name().unwrap_or_default()).is_file() {
        let shown = cluaiz_api::cep::roots::display(&current);
        eprintln!("{}", format!("Running the build at {shown}; the installed `cluaiz` is in {}", bin.display()).dimmed());
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // A helper run of the Windows OS sandbox confines one command and exits here; on a normal launch
    // this only marks the binary as able to serve as that helper
    cluaiz_agents::execution::os_sandbox::appcontainer::run_helper_if_requested();
    // ══ FORCE UTF-8 FOR WINDOWS CONSOLE ══
    #[cfg(windows)]
    unsafe {
        extern "system" {
            fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
        }
        SetConsoleOutputCP(65001);
    }
    // ggml's own log is errors only, unless the user set GGML_LOG_LEVEL to debug llama.cpp
    if std::env::var_os("GGML_LOG_LEVEL").is_none() {
        std::env::set_var("GGML_LOG_LEVEL", "ERROR");
    }
    color_eyre::install()?;

    // Colours only on a terminal (NO_COLOR is honoured by `colored` itself)
    if !std::io::stdout().is_terminal() {
        colored::control::set_override(false);
    }

    // `cluaiz -v` alone is the version (as in ollama); with a command, -v is verbose
    let raw: Vec<String> = std::env::args().collect();
    if raw.len() == 2 && raw[1] == "-v" {
        print!("{}", <Cli as clap::CommandFactory>::command().render_version());
        return Ok(());
    }
    // The grouped help with the wordmark (a command's own help stays clap's)
    if raw.len() == 2 && matches!(raw[1].as_str(), "-h" | "--help" | "help") {
        cli::help::print::<Cli>();
        ghost_note();
        return Ok(());
    }
    // `cluaiz help all`, `cluaiz help <command…> all`: every command and subcommand at once
    if raw.len() >= 3 && raw[1] == "help" && raw[2..].iter().any(|a| a == "all" || a == "--all") {
        let path: Vec<String> = raw[2..].iter().filter(|a| *a != "all" && *a != "--all").cloned().collect();
        if let Err(e) = cli::help::print_all::<Cli>(&path) {
            fail("help", e);
        }
        return Ok(());
    }
    // The window / tab title names the command ("Cluaiz · pull"), not the exe path the shell shows;
    // the shell puts its own title back when cluaiz exits
    if std::io::stdout().is_terminal() {
        let commands = <Cli as clap::CommandFactory>::command();
        let command = raw
            .iter()
            .skip(1)
            .find_map(|arg| commands.find_subcommand(arg).map(|found| found.get_name().to_owned()))
            .unwrap_or_else(|| "agent".to_owned());
        let _ = crossterm::execute!(std::io::stdout(), crossterm::terminal::SetTitle(format!("Cluaiz · {command}")));
    }
    let cli = Cli::parse_from(cli::args::normalize_llama_flags(raw));

    // Bare `cluaiz`: the agent when there is a terminal and a chat model, else the help
    let agent_by_default = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && (cluaiz_models::registry::InstalledStateRegistry::load().installed_models.values().any(|m| m.category == "chat")
            || cluaiz_security::PermissionSchema::load().get_active_chat_model().is_some_and(|m| chat::provider::find(&m).is_some()));
    if cli.command.is_none() && !agent_by_default {
        cli::help::print::<Cli>();
        ghost_note();
        return Ok(());
    }
    // The banner comes first: start-up work and its logs follow it, never above it
    let banner = match &cli.command {
        Some(CliCommand::Serve { .. }) => Some("serve"),
        Some(CliCommand::Run(_)) => Some("run"),
        Some(CliCommand::Show(_)) => Some("show"),
        Some(CliCommand::Pull { .. }) => Some("pull"),
        Some(CliCommand::Bench(_)) => Some("bench"),
        Some(CliCommand::Status) => Some("status"),
        Some(CliCommand::Calibrate) => Some("calibrate"),
        _ => None,
    };
    if let Some(what) = banner {
        cluaiz_terminal::mascot::banner(&[&format!("Cluaiz {} · {}", cluaiz_core::VERSION, what)]);
    }
    ghost_note();
    let screen = match &cli.command {
        Some(CliCommand::Agent(args)) => args.screen_enabled(),
        None => agent::AgentArgs::default().screen_enabled(),
        _ => false,
    };
    init_logging(cli.verbose, matches!(cli.command, Some(CliCommand::Serve { .. })), screen);
    cluaiz_runtime::register_loadable_quantizations();

    // 🚀 Cluaiz BOOTSTRAP (Local Dev-Sync & Registry Verification)
    let is_dev_sync = std::env::args().any(|arg| arg == "dev-sync");
    // A spinner while it runs; `serve` shows its start-up log lines instead
    let starting = (banner.is_some() && banner != Some("serve")).then(|| crate::ui::spinner::Spinner::start("Starting…"));
    let ignited = Bootstrapper::ignite(is_dev_sync).await;
    drop(starting);
    if let Err(e) = ignited {
        eprintln!("\n  {} [Cluaiz] Bootstrap Failed: {}\n", "❌".red(), e);
        std::process::exit(1);
    }

    let verbose = cli.verbose > 0;

    let command = cli.command.unwrap_or_else(|| CliCommand::Agent(agent::AgentArgs::default()));
    match command {
        CliCommand::Agent(args) => {
            if let Err(e) = agent::execute(args, verbose).await {
                fail("agent", e);
            }
        }
        CliCommand::Run(args) => {
            if let Err(e) = cli::run::execute(args, verbose).await {
                fail("run", e);
            }
        }
        CliCommand::Show(args) => {
            if let Err(e) = cli::show::execute(args, verbose).await {
                fail("show", e);
            }
        }
        CliCommand::List => {
            if let Err(e) = cli::list::execute().await {
                fail("list", e);
            }
        }
        CliCommand::Pull { model_id } => {
            if let Err(e) = crate::cli::pull::execute(&model_id).await {
                eprintln!("\n  {} [Cluaiz] Pull Error: {}\n", "❌".red(), e);
                std::process::exit(1);
            }
        }
        CliCommand::Restore { file } => {
            if let Err(e) = crate::cli::restore::execute(&file).await {
                eprintln!("\n  {} [Cluaiz] Restore Error: {}\n", "❌".red(), e);
                std::process::exit(1);
            }
        }
        CliCommand::Rm { model_id } => {
            if let Err(e) = crate::cli::rm::execute(&model_id).await {
                eprintln!("\n  {} [Cluaiz] Removal Error: {}\n", "❌".red(), e);
                std::process::exit(1);
            }
        }
        CliCommand::SelfCmd { command } => {
            if let Err(e) = cli::self_cmd::execute(command).await {
                fail("self", e);
            }
        }
        CliCommand::Ps => {
            if let Err(e) = cli::ps::execute().await {
                fail("ps", e);
            }
        }
        CliCommand::McpServer => {
            if let Err(e) = cli::mcp_server::run().await {
                fail("mcp-server", e);
            }
        }
        CliCommand::Serve { native_endpoint } => {
            if native_endpoint.is_some() {
                eprintln!("Starting the Cluaiz API server on its explicit local native endpoint ...");
            } else {
                let perms = cluaiz_security::PermissionSchema::load();
                eprintln!("Starting the Cluaiz API server on http://localhost:{} ...", cluaiz_api::api_port(&perms));
                if let Some(warning) = cluaiz_api::providers::open_server_warning(perms.api_auth.required) {
                    eprintln!("{} {warning}", "Note:".yellow().bold());
                }
            }
            // Automation runs next to the Engine and serves its automations.* methods at /v1/cep
            cluaiz_automation_host::install();
            if let Err(e) = cluaiz_api::run_daemon_with_native_endpoint(native_endpoint).await {
                fail("serve", e);
            }
        }
        CliCommand::Bench(args) => {
            if let Err(e) = cli::bench::execute(args, verbose).await {
                fail("bench", e);
            }
        }
        CliCommand::Config { command } => {
            if let Err(e) = cli::config_cmd::execute(command) {
                fail("config", e);
            }
        }
        CliCommand::Status => cli::status::execute(),
        CliCommand::Calibrate => {
            // The CUDA download uses reqwest's blocking client, which owns its own tokio runtime.
            // Dropping that runtime on an async worker panics, so the whole step runs on a
            // blocking thread.
            let provisioned = tokio::task::spawn_blocking(|| {
                let _ = cluaiz_hw::HardwareProber::calibrate();
                onnx_engine::cudnn_driver::provision_cuda_runtime_at_setup()
            })
            .await;
            match provisioned {
                Ok(Err(err)) => tracing::warn!("CUDA/cuDNN 9 runtime provisioning during calibrate returned: {}", err),
                Err(err) => tracing::warn!("calibrate step stopped: {}", err),
                Ok(Ok(_)) => {}
            }
            println!("Hardware profile re-scanned.");
            cli::status::execute();
        }
        CliCommand::Model { command } => match command {
            ModelCommand::SetChat { model_id } => {
                cluaiz_security::PermissionSchema::set_active_chat_model(model_id.clone());
                println!("Active chat model: {}", model_id);
            }
            ModelCommand::SetVector { model_id } => {
                if chat::provider::find(&model_id).is_some() {
                    fail("model", format!("{model_id} is a provider's model: use it in /v1/embeddings by its name. Engine memory and indexes use an installed embedding model, so the default vector model stays an installed one"));
                }
                cluaiz_security::PermissionSchema::set_active_embedding_model(model_id.clone());
                println!("Active vector model: {}", model_id);
            }
        },
        CliCommand::Permission { command } => {
            let mut schema = cluaiz_security::PermissionSchema::load();
            let Some(cmd) = command else {
                let row = |k: &str, v: String| println!("{:<20}{}", k, v);
                row("telemetry", schema.stream_telemetry.to_string());
                row("lazy-load", schema.lazy_load_model.to_string());
                row("port", schema.api_port.to_string());
                row("os-sandbox", schema.os_sandbox.clone());
                row("chat model", schema.get_active_chat_model().unwrap_or_else(|| "none".into()));
                row("vector model", schema.get_active_embedding_model().unwrap_or_else(|| "none".into()));
                eprintln!("{}", "Change one with `cluaiz permission <name> <value>`.".dimmed());
                return Ok(());
            };
            let result: Result<String> = (|| {
                Ok(match cmd {
                    PermissionCommand::Telemetry { status } => {
                        schema.stream_telemetry = on_off(&status)?;
                        format!("telemetry = {}", schema.stream_telemetry)
                    }
                    PermissionCommand::LazyLoad { status } => {
                        schema.lazy_load_model = on_off(&status)?;
                        format!("lazy-load = {}", schema.lazy_load_model)
                    }
                    PermissionCommand::Port { number } => {
                        schema.api_port = number;
                        format!("port = {}", schema.api_port)
                    }
                    PermissionCommand::OsSandbox { mode } => {
                        let mode = mode.trim().to_ascii_lowercase();
                        if !cluaiz_security::OS_SANDBOX_MODES.contains(&mode.as_str()) {
                            return Err(color_eyre::eyre::eyre!("os-sandbox must be one of: {}", cluaiz_security::OS_SANDBOX_MODES.join(", ")));
                        }
                        schema.os_sandbox = mode;
                        format!("os-sandbox = {}", schema.os_sandbox)
                    }
                })
            })();
            match result.and_then(|msg| schema.save().map(|_| msg).map_err(|e| color_eyre::eyre::eyre!("{}", e))) {
                Ok(msg) => println!("{}", msg),
                Err(e) => fail("permission", e),
            }
        }
        CliCommand::Token { command } => {
            let mut schema = cluaiz_security::PermissionSchema::load();
            match command {
                TokenCommand::Show { all } => {
                    schema.api_auth.sanitize_tokens();
                    if schema.api_auth.tokens.is_empty() {
                        println!("\n  {} No API tokens configured in permission.json.", "⚠️".yellow());
                        println!("  {} Run '{}' to create an access token.\n", "💡".cyan(), "cluaiz token create".bold().green());
                        return Ok(());
                    }
                    if all {
                        println!("\n  {} All Configured API Tokens ({}/5):", "🔐".cyan().bold(), schema.api_auth.tokens.len());
                        for (idx, token) in schema.api_auth.tokens.iter().enumerate() {
                            let tag = if idx == 0 { " (primary active)".green() } else { "".normal() };
                            println!("    {}. {}  {}{}", idx + 1, token.name, token.token.bold().green(), tag);
                        }
                        println!("  {} Auth Guard: {}\n", "🛡️".blue(), if schema.api_auth.required { "Enabled".green() } else { "Disabled (Local only)".yellow() });
                    } else {
                        let active_token = &schema.api_auth.tokens[0];
                        println!("\n  {} Active API Token ({}): {}", "🔑".yellow(), active_token.name, active_token.token.bold().green());
                        println!("  {} Auth Guard: {}", "🛡️".blue(), if schema.api_auth.required { "Enabled".green() } else { "Disabled (Local only)".yellow() });
                        println!("  {} Total Configured Tokens: {} (run 'cluaiz token show --all' to see all)\n", "🔢".cyan(), schema.api_auth.tokens.len());
                    }
                }
                TokenCommand::Create { name } => {
                    schema.api_auth.sanitize_tokens();
                    if schema.api_auth.tokens.len() >= 5 {
                        fail("token", "maximum of 5 API keys reached; remove one first");
                    }
                    let new_token = cluaiz_security::ApiAuth::generate_token();
                    let name = name.map(|n| n.trim().to_string()).unwrap_or_else(|| schema.api_auth.next_name());
                    if let Err(e) = schema.api_auth.add_token(&name, new_token.clone()) {
                        fail("token", e);
                    }
                    schema.api_auth.required = true;
                    if let Err(e) = schema.save() {
                        fail("token", e);
                    }
                    println!("\n  {} New API Token Created Successfully!", "✨".green().bold());
                    println!("  {} Token ({}): {}", "🔑".yellow(), name, new_token.bold().green());
                    println!("  {} Auth Guard: Enabled\n", "🛡️".blue());
                }
                TokenCommand::List => {
                    schema.api_auth.sanitize_tokens();
                    println!("\n  {} Configured API Tokens ({}/5):", "🔐".cyan().bold(), schema.api_auth.tokens.len());
                    if schema.api_auth.tokens.is_empty() {
                        println!("    No API tokens configured. Run 'cluaiz token create' to add one.");
                    } else {
                        for (idx, token) in schema.api_auth.tokens.iter().enumerate() {
                            let tag = if idx == 0 { " (primary)".green() } else { "".normal() };
                            println!("    {}. {}  {}{}", idx + 1, token.name, token.token.bold().green(), tag);
                        }
                    }
                    println!();
                }
                TokenCommand::Remove { token } => match schema.api_auth.remove_token(&token) {
                    Ok(_) => {
                        if schema.api_auth.tokens.is_empty() {
                            schema.api_auth.required = false;
                        }
                        if let Err(e) = schema.save() {
                            fail("token", e);
                        }
                        println!("  {} Token removed successfully.", "✅".green());
                    }
                    Err(err) => fail("token", err),
                },
            }
        }
        CliCommand::Automation { command } => {
            if let Err(e) = cli::automation::execute(command).await {
                fail("automation", e);
            }
        }
        CliCommand::Provider { command } => {
            if let Err(e) = cli::provider::execute(command).await {
                fail("provider", e);
            }
        }
        CliCommand::Skill { command } => {
            if let Err(e) = cli::component::execute("skill", command).await {
                fail("skill", e);
            }
        }
        CliCommand::Plugin { command } => {
            if let Err(e) = cli::component::execute("plugin", command).await {
                fail("plugin", e);
            }
        }
        CliCommand::Mcp { command } => {
            if let Err(e) = cli::component::execute("mcp", command).await {
                fail("mcp", e);
            }
        }
        CliCommand::Ingest { file_path } => {
            if let Err(e) = cli::ingest::execute(&file_path).await {
                fail("ingest", e);
            }
        }
        CliCommand::Storage(cli_cmd) => cli::storage::handle_storage_command(cli_cmd).await,
        CliCommand::DevSync { target, driver_name, profile } => {
            let env_mgr = cluaiz_core::EnvironmentManager::current();
            let global_dir = env_mgr.global_dir.clone();
            let local_dir = env_mgr.local_dir.clone();
            println!("⚙️  [DevSync] Manually synchronizing '{}' development artifacts to {}...", target, global_dir.display());
            let _ = std::fs::create_dir_all(&global_dir);
            core::bootstrapper::Bootstrapper::sync_dev_artifacts(&target, driver_name.as_deref(), global_dir.clone(), &profile)?;
            if local_dir != global_dir {
                println!("⚙️  [DevSync] Also synchronizing to local workspace {}...", local_dir.display());
                let _ = core::bootstrapper::Bootstrapper::sync_dev_artifacts(&target, driver_name.as_deref(), local_dir, &profile);
            }

            std::env::set_var("cluaiz_HOME", global_dir.to_string_lossy().to_string());
            let permissions = cluaiz_security::PermissionSchema::load();
            let _ = permissions.save();
            let _ = cluaiz_hw::HardwareProber::current();

            std::env::remove_var("cluaiz_HOME");

            println!("✅  [DevSync] Synchronization Complete.");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_add_parses_name_url_and_repeated_headers() {
        let cli = Cli::try_parse_from([
            "cluaiz", "mcp", "add", "gh", "--url", "https://x/mcp",
            "--header", "Authorization: Bearer ${T}", "--header", "X-A: b",
        ])
        .expect("mcp add should parse");
        match cli.command {
            Some(CliCommand::Mcp { command: ComponentCommand::Add { name, url, header } }) => {
                assert_eq!(name, "gh");
                assert_eq!(url, "https://x/mcp");
                assert_eq!(header, ["Authorization: Bearer ${T}", "X-A: b"]);
            }
            _ => panic!("expected `mcp add`"),
        }
    }

    #[test]
    fn mcp_add_without_url_fails() {
        assert!(Cli::try_parse_from(["cluaiz", "mcp", "add", "gh"]).is_err());
    }
}
