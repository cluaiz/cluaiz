//! Negotiation consumes audio.languages and audio.voices without guessing a package family.
use super::failure::Role;
use crate::handlers::audio::language::valid_tag;
use serde_json::Value;
#[derive(Debug, PartialEq, Eq)]
pub enum Coverage {
    Exact,
    PrimaryOnly,
    Unknown,
    Unsupported,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Support {
    pub recognition: Coverage,
    pub synthesis: Coverage,
    pub explicit_language: bool,
    pub coherent_input: bool,
    pub voice_mode: String,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidCatalogue,
    WrongModel,
    UnknownVoice,
    AmbiguousVoice,
    InvalidSelection,
}

fn coverage(tag: &str, available: &Value) -> Result<Coverage, Error> {
    let entries = available.as_array().ok_or(Error::InvalidCatalogue)?;
    let mut exact = false;
    let mut primary = false;
    let requested = tag.replace('_', "-");
    let base = requested.split('-').next().ok_or(Error::InvalidSelection)?;
    for entry in entries {
        let id = entry
            .as_str()
            .filter(|s| valid_tag(s))
            .ok_or(Error::InvalidCatalogue)?;
        exact |= id.replace('_', "-").eq_ignore_ascii_case(&requested);
        primary |= id.eq_ignore_ascii_case(base);
    }
    Ok(if exact {
        Coverage::Exact
    } else if primary {
        Coverage::PrimaryOnly
    } else if entries.is_empty() {
        Coverage::Unknown
    } else {
        Coverage::Unsupported
    })
}
/// Check one requested language at a time. Unknown coverage cannot authorize a fallback.
pub fn inspect(
    stt: &Value,
    tts: &Value,
    selection: (&str, &str),
    voice: &str,
    tag: &str,
) -> Result<Support, Error> {
    if !valid_tag(tag)
        || [selection.0, selection.1, voice]
            .iter()
            .any(|s| s.trim().is_empty())
    {
        return Err(Error::InvalidSelection);
    }
    if stt["model"] != selection.0 || tts["model"] != selection.1 {
        return Err(Error::WrongModel);
    }
    let voices = tts["data"].as_array().ok_or(Error::InvalidCatalogue)?;
    let mut matching = voices.iter().filter(|v| v["id"] == voice);
    let chosen = matching.next().ok_or(Error::UnknownVoice)?;
    if matching.next().is_some() {
        return Err(Error::AmbiguousVoice);
    }
    let caps = &tts["capabilities"];
    let explicit_language = match caps["language_control"].as_str() {
        Some("explicit") => true,
        Some("auto") => false,
        _ => return Err(Error::InvalidCatalogue),
    };
    let mode = caps["voice_mode"]
        .as_str()
        .filter(|m| !m.trim().is_empty())
        .ok_or(Error::InvalidCatalogue)?;
    let model = coverage(tag, &caps["languages"])?;
    let synthesis = match chosen.get("language") {
        Some(Value::String(lang)) => {
            let single = Value::Array(vec![Value::String(lang.clone())]);
            match (model, coverage(tag, &single)?) {
                (Coverage::Unsupported, _) | (_, Coverage::Unsupported) => Coverage::Unsupported,
                (Coverage::Unknown, _) => Coverage::Unknown,
                (Coverage::PrimaryOnly, _) | (_, Coverage::PrimaryOnly) => Coverage::PrimaryOnly,
                _ => Coverage::Exact,
            }
        }
        Some(Value::Null) if chosen["default"] == true => model,
        Some(Value::Null) if model == Coverage::Unsupported => Coverage::Unsupported,
        Some(Value::Null) => Coverage::Unknown,
        _ => return Err(Error::InvalidCatalogue),
    };
    Ok(Support {
        recognition: coverage(tag, &stt["data"])?,
        synthesis,
        explicit_language,
        coherent_input: caps["coherent_input"]
            .as_bool()
            .ok_or(Error::InvalidCatalogue)?,
        voice_mode: mode.into(),
    })
}
/// Which model a failed `inspect` is about, and a stable reason for the client
pub fn at_fault(error: &Error, stt: &Value, stt_id: &str) -> (Role, &'static str) {
    let declared = stt["data"].as_array();
    let readable = declared.is_some_and(|d| d.iter().all(|t| t.as_str().is_some_and(valid_tag)));
    match error {
        Error::WrongModel if stt["model"] != stt_id => (Role::Stt, "model_id_differs"),
        Error::WrongModel => (Role::Tts, "model_id_differs"),
        Error::InvalidCatalogue if !readable => (Role::Stt, "model_contract_error"),
        Error::InvalidCatalogue => (Role::Tts, "model_contract_error"),
        Error::UnknownVoice => (Role::Tts, "unknown_voice"),
        Error::AmbiguousVoice => (Role::Tts, "ambiguous_voice"),
        Error::InvalidSelection => (Role::Stt, "invalid_language"),
    }
}
