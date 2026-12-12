//! Storage callback implemented by agents; core owns the prompt format, not a database.
use super::HistoryEntry;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverrideRecord {
    pub text: Option<String>,
    pub history: Vec<HistoryEntry>,
}

impl OverrideRecord {
    pub fn validate(&self) -> Result<(), String> {
        if self.history.len() > super::HISTORY_KEEP || self.text.iter().chain(self.history.iter().map(|entry| &entry.text)).any(|text| text.chars().count() > super::MAX_CHARS) {
            return Err("Invalid stored prompt override or history length".into());
        }
        Ok(())
    }
}

pub trait OverrideStore: Send + Sync {
    /// None selects native files; Some(empty record) is a primary with no override.
    fn load(&self, home: &Path, id: &str) -> Result<Option<OverrideRecord>, String>;
    /// Store the current text and its bounded history together through the existing record layer.
    fn save(&self, home: &Path, id: &str, record: &OverrideRecord) -> Result<(), String>;
}

static STORE: LazyLock<RwLock<Option<Arc<dyn OverrideStore>>>> = LazyLock::new(|| RwLock::new(None));

/// Agents registers this at startup; standalone core users retain native files.
pub fn set_override_store(store: Arc<dyn OverrideStore>) {
    *STORE.write().unwrap_or_else(|error| error.into_inner()) = Some(store);
}

pub(super) fn current() -> Option<Arc<dyn OverrideStore>> {
    STORE.read().unwrap_or_else(|error| error.into_inner()).clone()
}
