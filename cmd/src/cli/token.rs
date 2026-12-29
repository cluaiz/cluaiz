//! `cluaiz token` (API keys in permission.json) and `cluaiz security alerts` (the Engine's security
//! alerts file). Both work on the files of the selected home, with or without a running Engine; a
//! running Engine reads permission.json again only when it restarts or through CEP `tokens.*`.

use clap::Subcommand;
use colored::Colorize;

#[derive(Subcommand)]
pub enum TokenCommand {
    /// Show the owner's session token: the Engine writes a new one to session.token in the Cluaiz
    /// home each time it starts; local clients (the App in a browser) connect with it
    Session,
    /// Show a key: the full key of a key stored plain, only the hint of a hashed key
    Show {
        /// Show every key
        #[arg(short, long)]
        all: bool,
    },
    /// Create a new API key for a new user, or for one that has a key already
    Create {
        /// The key's name (1 to 40 letters, digits, - or _); default: the first free key<N>
        #[arg(long)]
        name: Option<String>,
        /// The user the key signs in, as `cluaiz token list` shows it; default: a new user
        #[arg(long)]
        user: Option<String>,
    },
    /// List the keys (name, hint, expiry)
    #[command(alias = "ls")]
    List,
    /// Remove an API key
    #[command(alias = "rm")]
    Remove {
        /// The key, its name, its position or its hint
        token: String,
    },
}

#[derive(Subcommand)]
pub enum SecurityCommand {
    /// Security alerts (rate limit hit, wrong-key burst, new address, key expires soon), newest first
    Alerts {
        /// Only alerts not marked read
        #[arg(long)]
        unread: bool,
        /// Mark every alert read after showing them
        #[arg(long)]
        mark_read: bool,
    },
}

fn fail(error: impl std::fmt::Display) -> ! {
    eprintln!("{} token: {}", "error:".red().bold(), error);
    std::process::exit(1);
}

fn line(idx: usize, key: &cluaiz_security::ApiToken, full: bool) {
    let shown = match (&key.token, full) {
        (Some(token), true) => token.clone(),
        _ => key.shown_hint(),
    };
    let stored = if key.hash.is_some() { "hash" } else { "plain" };
    let expiry = key.expires_at.as_deref().unwrap_or("never");
    println!("    {}. {}  {}  (user {}, stored {stored}, expires {expiry})", idx + 1, key.name, shown.bold().green(), key.user_id());
}

pub fn execute(command: TokenCommand) {
    let mut schema = cluaiz_security::PermissionSchema::load();
    let settings = cluaiz_core::Settings::current().auth;
    schema.api_auth.sanitize_tokens();
    let guard = if schema.api_auth.required { "Enabled".green() } else { "Disabled (Local only)".yellow() };
    match command {
        TokenCommand::Session => session(),
        TokenCommand::Show { all } => {
            if schema.api_auth.tokens.is_empty() {
                println!("\n  No API tokens configured. Run '{}' to create one, or '{}' for the owner's session token.\n", "cluaiz token create".bold().green(), "cluaiz token session".bold().green());
                return;
            }
            let count = if all { schema.api_auth.tokens.len() } else { 1 };
            println!("\n  API keys ({}/{}):", schema.api_auth.tokens.len(), settings.max_api_keys);
            for (idx, key) in schema.api_auth.tokens.iter().take(count).enumerate() {
                line(idx, key, true);
            }
            if schema.api_auth.tokens.iter().any(|k| k.hash.is_some()) {
                println!("  A key stored as a hash cannot be shown again; rotate it (CEP tokens.rotate) for a new one.");
            }
            println!("  Auth Guard: {guard}\n");
        }
        TokenCommand::Create { name, user } => {
            if schema.api_auth.tokens.len() >= settings.max_api_keys {
                fail(format!("maximum of {} API keys reached (setting auth.max_api_keys); remove one first", settings.max_api_keys));
            }
            let token = cluaiz_security::ApiAuth::generate_token();
            let name = name.map(|n| n.trim().to_string()).unwrap_or_else(|| schema.api_auth.next_name());
            if let Err(e) = schema.api_auth.free(&name) {
                fail(e);
            }
            if user.as_ref().is_some_and(|user| !schema.api_auth.tokens.iter().any(|key| key.user_id() == *user)) {
                fail("no key signs in this user; see 'cluaiz token list'");
            }
            let user = user.unwrap_or_else(|| cluaiz_agents::memory::directory::new_user(&name).unwrap_or_else(|e| fail(e)).id);
            let mut key = cluaiz_security::ApiToken::new(&name, &token, settings.key_storage, chrono::Utc::now());
            key.user = Some(user.clone());
            if let Err(e) = schema.api_auth.add(key) {
                fail(e);
            }
            schema.api_auth.required = true;
            if let Err(e) = schema.save() {
                fail(e);
            }
            println!("\n  New API key ({name}, user {user}): {}", token.bold().green());
            if settings.key_storage == cluaiz_core::KeyStorage::Hash {
                println!("  Copy it now: it is stored as a hash and is not shown again.");
            }
            println!("  Auth Guard: Enabled\n");
        }
        TokenCommand::List => {
            println!("\n  API keys ({}/{}):", schema.api_auth.tokens.len(), settings.max_api_keys);
            for (idx, key) in schema.api_auth.tokens.iter().enumerate() {
                line(idx, key, false);
            }
            println!();
        }
        TokenCommand::Remove { token } => match schema.api_auth.remove_token(&token) {
            Ok(removed) => {
                if let Err(e) = schema.save() {
                    fail(e);
                }
                println!("  Key '{}' removed.", removed.name);
            }
            Err(err) => fail(err),
        },
    }
}

pub fn security(command: SecurityCommand) {
    match command {
        SecurityCommand::Alerts { unread, mark_read } => {
            let alerts = cluaiz_security::alerts::Alerts::in_home();
            let list = alerts.list(unread, 100);
            if list.is_empty() {
                println!("  No security alerts.");
            }
            for alert in &list {
                let mark = if alert.read { " " } else { "*" };
                println!("  {mark} #{} {} [{}] {}", alert.id, alert.at, alert.kind.yellow(), alert.message);
            }
            if mark_read {
                println!("  Marked {} alerts read.", alerts.mark_read(&[]));
            }
        }
    }
}

/// Prints the session token of the selected home, or says how to get one
fn session() {
    let Some(path) = cluaiz_api::auth::session_token_path() else { fail("no Cluaiz home") };
    match std::fs::read_to_string(&path) {
        Ok(token) if !token.trim().is_empty() => {
            println!("\n  Session token (owner, replaced each time the Engine starts):\n    {}", token.trim().bold().green());
            println!("  File: {}\n", path.display());
        }
        _ => println!("\n  No session token yet: start the Engine ('{}'); it writes one to {}\n", "cluaiz serve".bold().green(), path.display()),
    }
}
