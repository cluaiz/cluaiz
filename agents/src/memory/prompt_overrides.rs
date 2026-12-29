//! Core prompt callbacks over the existing record primary, replicas and outbox.
use super::{backends::records, directory};
use cluaiz_core::prompts::{set_override_store, OverrideRecord, OverrideStore};
use std::path::Path;

struct Records;

/// The Engine has one set of prompts, whichever organisation is open: its records are the machine's own user's
pub(super) fn org() -> String { directory::personal_org(directory::LOCAL_USER) }

fn check(home: &Path) -> Result<(), String> {
    if home != cluaiz_core::EnvironmentManager::current().global_dir {
        return Err("Prompt store does not belong to the current Engine home".into());
    }
    Ok(())
}

impl OverrideStore for Records {
    fn load(&self, home: &Path, id: &str) -> Result<Option<OverrideRecord>, String> {
        check(home)?;
        if records::files_primary("prompt", id).map_err(|error| error.to_string())? { return Ok(None); }
        let record: OverrideRecord = records::get_for_org("prompt", id, &org()).map_err(|error| error.to_string())?
            .map(|body| serde_json::from_str(&body).map_err(|error| error.to_string())).transpose()?.unwrap_or_default();
        record.validate()?;
        Ok(Some(record))
    }

    fn save(&self, home: &Path, id: &str, record: &OverrideRecord) -> Result<(), String> {
        check(home)?;
        let body = serde_json::to_string(record).map_err(|error| error.to_string())?;
        records::put_native("prompt", id, &org(), &body).map_err(|error| error.to_string())
    }
}

pub(crate) fn register() { set_override_store(std::sync::Arc::new(Records)); }

#[cfg(test)]
#[path = "test_prompt_overrides.rs"]
mod tests;
