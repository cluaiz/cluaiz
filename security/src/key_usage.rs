//! When each API key was last used, for `tokens.list`. Kept in `config/api_key_usage.json`, not in
//! `permission.json`, so a request never rewrites the file that holds the keys (a write there could race
//! `tokens.create`). The file is written at most once a minute; a crash loses at most that minute.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Usage {
    loaded: bool,
    last_used: HashMap<String, String>,
    written: Option<Instant>,
}

static USAGE: std::sync::LazyLock<Mutex<Usage>> = std::sync::LazyLock::new(|| Mutex::new(Usage { loaded: false, last_used: HashMap::new(), written: None }));

fn file() -> std::path::PathBuf {
    cluaiz_core::EnvironmentManager::current().config_dir().join("api_key_usage.json")
}

fn load(usage: &mut Usage) {
    if !usage.loaded {
        usage.loaded = true;
        if let Ok(text) = std::fs::read_to_string(file()) {
            usage.last_used = serde_json::from_str(&text).unwrap_or_default();
        }
    }
}

/// Records a use of the key `name` now
pub fn touch(name: &str) {
    let mut usage = USAGE.lock().unwrap_or_else(|e| e.into_inner());
    load(&mut usage);
    usage.last_used.insert(name.to_string(), chrono::Utc::now().to_rfc3339());
    if usage.written.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
        usage.written = Some(Instant::now());
        if let Ok(text) = serde_json::to_string_pretty(&usage.last_used) {
            let _ = std::fs::write(file(), text);
        }
    }
}

/// The last use of every key that was used (RFC 3339)
pub fn all() -> HashMap<String, String> {
    let mut usage = USAGE.lock().unwrap_or_else(|e| e.into_inner());
    load(&mut usage);
    usage.last_used.clone()
}
