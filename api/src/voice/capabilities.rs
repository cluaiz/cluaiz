//! Negotiation consumes audio.languages and audio.voices without guessing a package family.
pub use super::language_match::Coverage;
use super::{failure::Role, language_match::{best, Found}};
use crate::handlers::audio::language::valid_tag;
use serde_json::Value;
#[derive(Debug, PartialEq, Eq)]
pub struct Support {
    pub recognition: Coverage,
    pub synthesis: Coverage,
    /// The declared tags the models are given, in their own spelling. `None`: the request's own tag
    pub recognition_tag: Option<String>,
    pub synthesis_tag: Option<String>,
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

fn coverage<'a>(tag: &str, available: &'a Value) -> Result<Found<'a>, Error> {
    let entries = available.as_array().ok_or(Error::InvalidCatalogue)?;
    let declared: Option<Vec<&str>> = entries.iter().map(Value::as_str).collect();
    best(tag, &declared.ok_or(Error::InvalidCatalogue)?).ok_or(Error::InvalidCatalogue)
}
/// The spelling the recognition model has for a language, or `None` when it does not read it for certain
pub fn read(tag: &str, stt: &Value) -> Option<String> {
    let found = coverage(tag, &stt["data"]).ok().filter(|f| f.coverage != Coverage::Unsupported)?;
    found.tag.map(str::to_owned)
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
    let read = coverage(tag, &stt["data"])?;
    let synthesis = match chosen.get("language") {
        // The voice decides which region is heard, the list of the model whether it can be asked for
        Some(Value::String(lang)) => {
            let voice = best(tag, &[lang.as_str()]).ok_or(Error::InvalidCatalogue)?;
            let coverage = voice.coverage.max(model.coverage);
            Found { coverage, tag: voice.tag.filter(|_| coverage != Coverage::Unsupported) }
        }
        Some(Value::Null) if chosen["default"] == true || model.coverage == Coverage::Unsupported => model,
        Some(Value::Null) => Found { coverage: Coverage::Unknown, tag: None },
        _ => return Err(Error::InvalidCatalogue),
    };
    Ok(Support {
        recognition: read.coverage,
        synthesis: synthesis.coverage,
        recognition_tag: read.tag.map(str::to_owned),
        synthesis_tag: synthesis.tag.map(str::to_owned),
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
    let readable = declared.is_some_and(|d| {
        let valid = |t: &Value| t.as_str().is_some_and(valid_tag);
        d.iter().all(Value::is_string) && (d.is_empty() || d.iter().any(valid))
    });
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
