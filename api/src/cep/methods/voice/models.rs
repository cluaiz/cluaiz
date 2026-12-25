use super::{
    super::{
        agents,
        audio::{languages, voices, CatalogParams},
    },
    access::invalid,
};
use crate::{
    cep::CallCtx,
    handlers::audio::language::valid_tag,
    voice::{
        capabilities::{at_fault, inspect, read, Coverage},
        failure::Role,
        policy,
        refusal::for_role,
    },
};
use cluaiz_cep::{Call, CepError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "VoiceCallSettings")]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    /// An installed speech-to-text model
    pub stt: String,
    /// A chat model: an installed one, or `<provider>/<model>` of a provider in providers.json
    pub chat: String,
    /// An installed text-to-speech model
    pub tts: String,
    /// A voice of that model, from `audio.voices`
    pub voice: String,
    /// The language spoken in the call, such as `hi`, `pt-BR` or `zh-Hant`. `coverage` in the reply tells
    /// which region or script the models really use
    pub language: String,
    /// Languages the user speaks besides, such as `["hi", "en"]`, 8 at most. What they say is then recognized in the
    /// one of these and `language` it sounds like, again in each turn. Without it: `voice.languages`; with neither,
    /// everything is read as `language`. Those the model does not know are left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// How to answer aloud, for this call only: it is not written to the chat
    #[serde(default)]
    pub spoken_instruction: Option<String>,
    /// The approval mode of the jobs this call starts: `full_access`, `sandboxed` or `strict`. Never looser
    /// than the Engine's own mode, which counts without it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<String>,
    /// Milliseconds of silence at the start of the call before the voice speaks first, in one sentence that
    /// fits the chat: 200 to 30000, 0 = never. Without it: `voice.greet_after_ms`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub greet_after_ms: Option<u64>,
    /// Milliseconds nobody talks before the voice says what the running jobs have done meanwhile: 5000 to
    /// 600000, 0 = never. Without it: `voice.update_after_ms`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_after_ms: Option<u64>,
    /// How fast the voice speaks: 0.5 to 2.0, 1.0 is its own pace. Only for a model with
    /// `capabilities.speed` in `audio.voices`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}
#[derive(Clone)]
pub(super) struct Models {
    pub settings: Settings,
    /// The chat model is a provider's: it uses no slot of this machine
    pub cloud: bool,
    pub explicit: bool,
    pub speak: bool,
    /// The speech model has a speed
    pub paced: bool,
    pub coverage: Value,
    /// The tags the speech models are asked for: declared ones, or the caller's own
    pub stt_language: String,
    pub tts_language: String,
    /// The languages the user may be speaking, when there are several: each recording is heard in one of them
    pub heard: Vec<String>,
}
/// Languages of one call at most
const LANGUAGES: usize = 8;
impl Models {
    /// Why no job can start with the installed model of this call. A client shows it: a small model that is told
    /// to say it does not always do so
    pub(super) fn no_jobs(&self, slots: u32) -> Option<Value> {
        let why = policy::background(slots).err().filter(|_| !self.cloud)?;
        Some(json!({"reason":why.kind(),"message":why.message}))
    }
}
/// Refuses a mode that does not exist
pub(super) fn approval_mode(path: &str, mode: Option<&str>) -> Result<(), CepError> {
    let known = cluaiz_security::chat_security_mode("full_access", mode);
    known.map(drop).map_err(|why| invalid(path, &why))
}
impl Settings {
    pub fn greet_after(&self) -> u64 {
        self.greet_after_ms.unwrap_or_else(|| cluaiz_core::Settings::current().voice.greet_after_ms)
    }
    pub fn update_after(&self) -> u64 {
        self.update_after_ms.unwrap_or_else(|| cluaiz_core::Settings::current().voice.update_after_ms)
    }
    /// The settings about talking. `paced`: the speech model has a speed
    pub fn check_talk(&self, paced: bool) -> Result<(), CepError> {
        let within = |ms: Option<u64>, allowed: std::ops::RangeInclusive<u64>| ms.is_none_or(|ms| ms == 0 || allowed.contains(&ms));
        if !within(self.greet_after_ms, cluaiz_core::voice::GREET_AFTER) {
            return Err(invalid("settings.greet_after_ms", "0, or 200 to 30000"));
        }
        if !within(self.update_after_ms, cluaiz_core::voice::UPDATE_AFTER) {
            return Err(invalid("settings.update_after_ms", "0, or 5000 to 600000"));
        }
        match self.speed.filter(|speed| *speed != 1.0) {
            Some(speed) if !(0.5..=2.0).contains(&speed) => Err(invalid("settings.speed", "0.5 to 2.0")),
            Some(_) if !paced => Err(invalid("settings.speed", "This speech model has one speed")),
            _ => Ok(()),
        }
    }
    /// Whether the chat model is a provider's
    fn check(&self) -> Result<bool, CepError> {
        let ids = [
            ("settings.stt", &self.stt),
            ("settings.chat", &self.chat),
            ("settings.tts", &self.tts),
            ("settings.voice", &self.voice),
        ];
        let bad = |id: &str| id.trim().is_empty() || id.len() > 256 || id.trim() != id;
        if let Some((path, _)) = ids.into_iter().find(|(_, id)| bad(id)) {
            return Err(invalid(
                path,
                "1 to 256 characters without spaces around them",
            ));
        }
        if self
            .spoken_instruction
            .as_ref()
            .is_some_and(|x| x.chars().count() > 2048)
        {
            return Err(invalid(
                "settings.spoken_instruction",
                "At most 2048 characters",
            ));
        }
        approval_mode("settings.approval_mode", self.approval_mode.as_deref())?;
        for (role, id) in [(Role::Stt, &self.stt), (Role::Tts, &self.tts)] {
            crate::providers::refuse_provider_model(id, "Speech in a call")
                .map_err(|e| for_role(role, e))?;
        }
        // The answer comes from the chat itself, which also runs a provider's model
        if crate::providers::target_for_model(Some(&self.chat)).is_some() {
            return Ok(true);
        }
        agents::installed(&self.chat).map_err(|e| for_role(Role::Chat, e))?;
        Ok(false)
    }
    /// The languages a recording may be in, `first` before the others. Empty when it is only that one
    fn heard(&self, first: &str, stt: &Value) -> Result<Vec<String>, CepError> {
        let more = self.languages.clone().unwrap_or_else(|| cluaiz_core::Settings::current().voice.languages);
        if more.len() > LANGUAGES || !more.iter().all(|tag| valid_tag(tag)) {
            return Err(invalid("settings.languages", "At most 8 language tags such as hi or en-US"));
        }
        let mut heard = vec![first.to_owned()];
        for tag in more.iter().filter_map(|tag| read(tag, stt)) {
            if !heard.contains(&tag) {
                heard.push(tag);
            }
        }
        Ok(if heard.len() > 1 { heard } else { Vec::new() })
    }
    pub async fn resolve(self, ctx: &CallCtx, call: &Call) -> Result<Models, CepError> {
        if call.principal.roots.is_some() {
            return Err(CepError::forbidden("roots"));
        }
        let cloud = self.check()?;
        let get = |id: &String| CatalogParams {
            model: Some(id.clone()),
        };
        let stt = languages(ctx.clone(), call.clone(), get(&self.stt)).await;
        let stt = stt.map_err(|e| for_role(Role::Stt, e))?;
        let tts = voices(ctx.clone(), call.clone(), get(&self.tts)).await;
        let tts = tts.map_err(|e| for_role(Role::Tts, e))?;
        let models = (self.stt.as_str(), self.tts.as_str());
        let caps = inspect(&stt, &tts, models, &self.voice, &self.language).map_err(|e| {
            let (role, reason) = at_fault(&e, &stt, &self.stt);
            for_role(
                role,
                CepError::conflict(reason, "The call cannot use these settings"),
            )
        })?;
        if caps.recognition == Coverage::Unsupported {
            let message = "The recognition model does not declare this language";
            return Err(for_role(
                Role::Stt,
                CepError::conflict("unsupported_language", message),
            ));
        }
        let paced = tts["capabilities"]["speed"] == true;
        self.check_talk(paced)?;
        let declared = stt["data"].as_array().is_some_and(|tags| !tags.is_empty());
        if caps.recognition == Coverage::Unknown && caps.recognition_tag.is_none() && declared {
            let message = "The recognition model reads this language in several scripts. Name one, from audio.languages";
            return Err(for_role(
                Role::Stt,
                CepError::conflict("script_required", message),
            ));
        }
        let coverage = json!({
            "recognition":format!("{:?}",caps.recognition),"recognition_language":caps.recognition_tag,
            "synthesis":format!("{:?}",caps.synthesis),"synthesis_language":caps.synthesis_tag,
            "voice_mode":caps.voice_mode,"coherent_input":caps.coherent_input});
        let own = || self.language.clone();
        let stt_language = caps.recognition_tag.unwrap_or_else(own);
        let mut coverage = coverage;
        let heard = self.heard(&stt_language, &stt)?;
        if !heard.is_empty() {
            coverage["recognition_languages"] = json!(heard);
        }
        Ok(Models {
            stt_language,
            heard,
            tts_language: caps.synthesis_tag.unwrap_or_else(own),
            settings: self,
            cloud,
            explicit: caps.explicit_language,
            speak: caps.synthesis != Coverage::Unsupported,
            paced,
            coverage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_hears_the_languages_of_its_user() {
        let settings = |languages: Value| -> Settings {
            serde_json::from_value(json!({"stt":"a","chat":"b","tts":"c","voice":"d","language":"en-US","languages":languages})).unwrap()
        };
        let stt = json!({"data":["en","hi","ur"]});
        let heard = |languages| settings(languages).heard("en", &stt);
        // Hindi in a call with an English voice is not forced into English words
        assert_eq!(heard(json!(["hi-IN", "en-US", "hi"])).unwrap(), ["en", "hi"]);
        // One language is no choice, and one the model does not know is none either
        for one in [json!(null), json!([]), json!(["en"]), json!(["xx"])] {
            assert!(heard(one.clone()).unwrap().is_empty(), "{one}");
        }
        for bad in [json!(["not a tag"]), json!([""]), json!(vec!["hi"; 9])] {
            assert!(heard(bad.clone()).is_err(), "{bad}");
        }
    }
    #[test]
    fn the_settings_about_talking_have_bounds() {
        let settings = |more: Value| -> Settings {
            let mut all = json!({"stt":"a","chat":"b","tts":"c","voice":"d","language":"hi"});
            all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            serde_json::from_value(all).unwrap()
        };
        for good in [json!({}), json!({"greet_after_ms":0,"update_after_ms":0}), json!({"greet_after_ms":200,"update_after_ms":600000,"speed":2.0})] {
            assert!(settings(good.clone()).check_talk(true).is_ok(), "{good}");
        }
        for bad in [json!({"greet_after_ms":100}), json!({"greet_after_ms":30001}), json!({"update_after_ms":1000}), json!({"speed":0.4}), json!({"speed":2.5})] {
            assert!(settings(bad.clone()).check_talk(true).is_err(), "{bad}");
        }
        assert!(settings(json!({"speed":1.0})).check_talk(false).is_ok());
        assert!(settings(json!({"speed":1.2})).check_talk(false).is_err(), "a voice with one speed");
    }
}
