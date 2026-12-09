//! Core prompt callbacks over the existing record primary, replicas and outbox.
use super::{backends::records, directory};
use cluaiz_core::prompts::{set_override_store, OverrideRecord, OverrideStore};
use std::path::Path;

struct Records;

fn scope(home: &Path, id: &str) -> Result<(String, String), String> {
    if home != cluaiz_core::EnvironmentManager::current().global_dir {
        return Err("Prompt store does not belong to the current Engine home".into());
    }
    let org = directory::working_org(directory::LOCAL_USER).map_err(|error| error.to_string())?;
    Ok((format!("{org}/{id}"), org))
}

impl OverrideStore for Records {
    fn load(&self, home: &Path, id: &str) -> Result<Option<OverrideRecord>, String> {
        let (key, org) = scope(home, id)?;
        if records::files_primary("prompt", &key).map_err(|error| error.to_string())? { return Ok(None); }
        let record: OverrideRecord = records::get_for_org("prompt", &key, &org).map_err(|error| error.to_string())?
            .map(|body| serde_json::from_str(&body).map_err(|error| error.to_string())).transpose()?.unwrap_or_default();
        record.validate()?;
        Ok(Some(record))
    }

    fn save(&self, home: &Path, id: &str, record: &OverrideRecord) -> Result<(), String> {
        let (key, org) = scope(home, id)?;
        let body = serde_json::to_string(record).map_err(|error| error.to_string())?;
        records::put_native("prompt", &key, &org, &body).map_err(|error| error.to_string())
    }
}

pub(crate) fn register() { set_override_store(std::sync::Arc::new(Records)); }

#[cfg(test)]
#[path = "test_prompt_overrides.rs"]
mod tests;
