//! The settings of a user's Assistant: `users/<id>/assistant.json`, beside `user.json`.
//!
//! The Engine keeps the whole object and reads nothing in it: which settings there are is the App's. So a newer
//! App adds one without an Engine update, and every device of the user gets the same ones. It is no field of
//! `user.json`, which is read at every access check and shown to colleagues in part; this one nobody else reads.

use super::*;

pub(super) const KIND: &str = "user_assistant";
/// The user's words, a model and some switches
pub const MAX_ASSISTANT_BYTES: usize = 64 * 1024;

fn file(id: &str) -> PathBuf {
    user_dir(id).join("assistant.json")
}

pub(super) fn native(id: &str) -> Result<Option<String>> {
    match std::fs::read_to_string(file(id)) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_native(id: &str, body: &str) -> Result<()> {
    anyhow::ensure!(body.len() <= MAX_ASSISTANT_BYTES && serde_json::from_str::<serde_json::Value>(body)?.is_object(), "Not the settings of an Assistant");
    write_native_json(&file(id), body)
}

/// What the user set for their Assistant; None: nothing yet
pub fn assistant_settings(id: &str) -> Result<Option<serde_json::Value>> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    let body = if records::default_files_primary()? { native(id)? } else { records::get(KIND, id)? };
    Ok(body.map(|body| serde_json::from_str(&body)).transpose()?)
}

/// Keeps `settings`, a JSON object, in place of what was there
pub fn set_assistant_settings(id: &str, settings: &serde_json::Value) -> Result<()> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    let _write = USER_FILES.lock().unwrap_or_else(|error| error.into_inner());
    make_user(id)?;
    let body = serde_json::to_string_pretty(settings)?;
    write_native(id, &body)?;
    records::put_native(KIND, id, &personal_org(id), &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_settings_are_a_file_of_the_user() -> Result<()> {
        if !super::super::super::test_home::run("memory::directory::assistant::tests::the_settings_are_a_file_of_the_user")? { return Ok(()); }
        assert_eq!(assistant_settings("u_sita")?, None);
        let wanted = json!({ "words": "Short answers", "every": true });
        set_assistant_settings("u_sita", &wanted)?;
        assert_eq!((assistant_settings("u_sita")?, file("u_sita").is_file()), (Some(wanted), true));
        assert_eq!(native_records(KIND)?.len(), 1);
        for wrong in [json!("text"), json!({ "words": "x".repeat(MAX_ASSISTANT_BYTES) })] {
            assert!(set_assistant_settings("u_sita", &wrong).is_err());
        }
        merge_native(KIND, "u_sita", &personal_org("u_sita"), "{}")?;
        assert_eq!(assistant_settings("u_sita")?, Some(json!({})));
        Ok(())
    }
}
