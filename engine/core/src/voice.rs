//! Voice call settings (`voice` in `config/settings.json`): how many calls may be open, how long a
//! silent client keeps one, how long the models may take, how much a model thinks before a spoken
//! answer, how much of an answer is spoken, and the limits of background jobs (`work.*`). Read
//! when a call or a job starts and for each turn, so a change needs no restart. The packet and playback
//! sizes are part of the protocol, not settings.

use crate::settings::{FeatureState, ThinkingBudget};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VoiceSettings {
    /// Calls open at once in this Engine
    pub max_calls: usize,
    /// Calls one user may have open at once. It does not apply while API authentication is off:
    /// every device is the same user then
    pub max_calls_per_user: usize,
    /// Seconds a call stays open without a request from its client
    pub lease_seconds: u64,
    /// Seconds recognition, answer and speech of one turn may take together; playback is not counted
    pub turn_seconds: u64,
    /// Thinking before a spoken answer, as `optimization.think_mode` for chats: `off`, `on` or `auto`.
    /// The caller hears nothing while a model thinks
    pub think_mode: FeatureState,
    /// How much a model may think then, as `optimization.reasoning_effort` for chats
    pub reasoning_effort: ThinkingBudget,
    /// Characters of an answer that are spoken, up to the end of a sentence; the rest is text only
    pub max_spoken_characters: usize,
    /// The latest `work.start` requests of one user that are recognised when they are repeated
    pub remembered_jobs_per_user: usize,
    /// The same for all users together
    pub remembered_jobs: usize,
    /// Seconds such a request is remembered
    pub remember_jobs_seconds: u64,
    /// Background jobs one user may have running at once
    pub max_jobs_per_user: usize,
    /// Agents of a chat for one kind of work (`with` of `start_job`) that a call may have. When there are as many,
    /// more work of the kind goes to one of them and waits for its turn
    pub agents_per_kind: usize,
    /// How often the agent of a job is told that it has not used the tool its work needs
    pub tool_reminders: usize,
    /// Seconds one job may take, with the waiting for its approvals
    pub job_seconds: u64,
    /// How much an installed model may think in a job when it corrects something it wrote for an automation or
    /// an agent: the answer names the place, so a long thought only makes the user wait. As
    /// `optimization.reasoning_effort`; a number is tokens, 0 none
    pub correct_effort: ThinkingBudget,
    /// Milliseconds without speech from either side before a call tells the result of a job by itself
    pub report_after_ms: u64,
    /// Milliseconds of silence at the start of a call before the voice speaks first. 0: never
    pub greet_after_ms: u64,
    /// Milliseconds nobody talks before a call says what the running jobs have done meanwhile. 0: never
    pub update_after_ms: u64,
    /// After an answer without a function, the model is asked once more whether work has to be given out.
    /// It takes one short step of an installed model, or one more request to a provider
    pub check_promises: bool,
    /// Languages the users of this Engine speak in calls, such as `["hi", "en"]`, for a client that names none
    /// (`settings.languages` of `voice.start`). Each recording is heard in one of them or in the language of the call
    pub languages: Vec<String>,
    /// Transcribe while the user talks: the words appear at once, and the answer begins earlier
    pub live_transcript: bool,
    /// Milliseconds between two of these texts at least; a slow machine takes longer
    pub live_transcript_every_ms: u64,
    /// Percent of the time the recognition model may work while the user talks. Lower is slower text
    /// and less heat
    pub live_transcript_load: u32,
}
/// What the two may be besides 0
pub const GREET_AFTER: RangeInclusive<u64> = 200..=30_000;
pub const UPDATE_AFTER: RangeInclusive<u64> = 5_000..=600_000;

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            max_calls: 32,
            max_calls_per_user: 4,
            lease_seconds: 120,
            turn_seconds: 180,
            think_mode: FeatureState::Off,
            reasoning_effort: ThinkingBudget::Auto,
            max_spoken_characters: 4096,
            remembered_jobs_per_user: 128,
            remembered_jobs: 1024,
            remember_jobs_seconds: 3600,
            max_jobs_per_user: 4,
            agents_per_kind: 1,
            tool_reminders: 1,
            job_seconds: 3600,
            correct_effort: ThinkingBudget::Tokens(256),
            report_after_ms: 1500,
            greet_after_ms: 1500,
            update_after_ms: 20_000,
            check_promises: true,
            languages: Vec::new(),
            live_transcript: true,
            live_transcript_every_ms: 200,
            live_transcript_load: 75,
        }
    }
}

/// What an organisation chooses for its own calls; a value left out is the Engine's
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OrgVoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub think_mode: Option<FeatureState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ThinkingBudget>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "crate::later::write")]
    pub later: crate::Later,
}

impl OrgVoice {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl VoiceSettings {
    /// The thinking of one spoken answer. Off comes with an effort of zero: a model that cannot leave
    /// its thinking out then closes it at once, instead of thinking unheard
    pub fn thinking(&self, org: &OrgVoice) -> (FeatureState, ThinkingBudget) {
        let mode = org.think_mode.unwrap_or(self.think_mode);
        let effort = org.reasoning_effort.unwrap_or(self.reasoning_effort);
        (mode, if mode == FeatureState::Off { ThinkingBudget::Tokens(0) } else { effort })
    }
    /// A partial update (only the keys a client changed); unknown keys and bad values are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let patch = patch.as_object().ok_or("voice settings update must be a JSON object")?;
        let s: Self = crate::serving::merge_flat(self, patch)?;
        let checks: [(&str, u64, RangeInclusive<u64>); 17] = [
            ("max_calls", s.max_calls as u64, 1..=10_000),
            ("max_calls_per_user", s.max_calls_per_user as u64, 1..=s.max_calls as u64),
            // Longer than the longest wait of `voice.events` (30 s), or a waiting client loses its call
            ("lease_seconds", s.lease_seconds, 40..=3600),
            ("turn_seconds", s.turn_seconds, 5..=3600),
            ("max_spoken_characters", s.max_spoken_characters as u64, 1..=65_536),
            ("remembered_jobs_per_user", s.remembered_jobs_per_user as u64, 1..=s.remembered_jobs as u64),
            ("remembered_jobs", s.remembered_jobs as u64, 1..=100_000),
            // The task of a job is kept for `job_seconds`, so a longer memory would name tasks that are gone
            ("remember_jobs_seconds", s.remember_jobs_seconds, 60..=s.job_seconds.max(60)),
            // The Engine runs at most 8 tasks of one user
            ("max_jobs_per_user", s.max_jobs_per_user as u64, 1..=8),
            ("agents_per_kind", s.agents_per_kind as u64, 1..=8),
            ("tool_reminders", s.tool_reminders as u64, 0..=3),
            ("job_seconds", s.job_seconds, 60..=43_200),
            ("report_after_ms", s.report_after_ms, 200..=60_000),
            // 0 switches both off
            ("greet_after_ms", if s.greet_after_ms == 0 { 200 } else { s.greet_after_ms }, GREET_AFTER),
            ("update_after_ms", if s.update_after_ms == 0 { 5_000 } else { s.update_after_ms }, UPDATE_AFTER),
            ("live_transcript_every_ms", s.live_transcript_every_ms, 50..=60_000),
            ("live_transcript_load", u64::from(s.live_transcript_load), 1..=100),
        ];
        let tag = |t: &String| (2..=35).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if s.languages.len() > 8 || !s.languages.iter().all(tag) {
            return Err("languages must be at most 8 language tags such as hi or en-US".to_owned());
        }
        match checks.iter().find(|(_, value, allowed)| !allowed.contains(value)) {
            Some((name, _, allowed)) => Err(format!("{name} must be {} to {}", allowed.start(), allowed.end())),
            None => Ok(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_hold_and_patches_are_checked() {
        let base = VoiceSettings::default();
        assert_eq!((base.max_calls, base.max_calls_per_user, base.lease_seconds, base.turn_seconds), (32, 4, 120, 180));
        assert_eq!(base.max_spoken_characters, 4096);
        assert_eq!((base.remembered_jobs_per_user, base.remembered_jobs, base.remember_jobs_seconds), (128, 1024, 3600));
        assert_eq!((base.max_jobs_per_user, base.job_seconds, base.report_after_ms), (4, 3600, 1500));
        assert!(base.languages.is_empty());
        assert_eq!(base.merged_with(&json!({ "languages": ["hi", "en-US"] })).unwrap().languages, ["hi", "en-US"]);
        assert_eq!((base.agents_per_kind, base.tool_reminders), (1, 1));
        assert_eq!(base.merged_with(&json!({ "agents_per_kind": 3, "tool_reminders": 0 })).unwrap().agents_per_kind, 3);
        assert_eq!(base.correct_effort, ThinkingBudget::Tokens(256));
        assert_eq!(base.merged_with(&json!({ "correct_effort": "low" })).unwrap().correct_effort, ThinkingBudget::Low);
        assert_eq!((base.greet_after_ms, base.update_after_ms), (1500, 20_000));
        assert!(base.check_promises && !base.merged_with(&json!({ "check_promises": false })).unwrap().check_promises);
        let quiet = base.merged_with(&json!({ "greet_after_ms": 0, "update_after_ms": 0 })).unwrap();
        assert_eq!((quiet.greet_after_ms, quiet.update_after_ms), (0, 0));
        assert_eq!((base.live_transcript, base.live_transcript_every_ms, base.live_transcript_load), (true, 200, 75));
        let s = base.merged_with(&json!({ "max_calls": 2, "max_calls_per_user": 2 })).unwrap();
        assert_eq!((s.max_calls, s.max_calls_per_user, s.turn_seconds), (2, 2, 180));
        for bad in [
            json!({ "max_calls": 0 }), json!({ "max_calls": 3 }), json!({ "max_calls_per_user": 33 }), json!({ "lease_seconds": 30 }),
            json!({ "turn_seconds": 0 }), json!({ "max_spoken_characters": 0 }), json!({ "remembered_jobs": 1 }),
            json!({ "remember_jobs_seconds": 1 }), json!({ "remember_jobs_seconds": 3601 }), json!({ "unknown": 2 }), json!(3),
            json!({ "correct_effort": "lots" }), json!({ "max_jobs_per_user": 0 }), json!({ "max_jobs_per_user": 9 }), json!({ "job_seconds": 59 }), json!({ "agents_per_kind": 0 }), json!({ "agents_per_kind": 9 }), json!({ "tool_reminders": 4 }), json!({ "languages": ["not a tag"] }), json!({ "languages": "hi" }), json!({ "report_after_ms": 0 }),
            json!({ "greet_after_ms": 199 }), json!({ "greet_after_ms": 30_001 }), json!({ "update_after_ms": 4_999 }), json!({ "update_after_ms": 600_001 }),
            json!({ "live_transcript_every_ms": 0 }), json!({ "live_transcript_load": 0 }), json!({ "live_transcript_load": 101 }),
        ] {
            assert!(base.merged_with(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_call_thinks_as_its_organisation_chose() {
        let engine = VoiceSettings::default();
        let org = |v| serde_json::from_value::<OrgVoice>(v).unwrap();
        assert_eq!(engine.thinking(&org(json!({}))).0, FeatureState::Off, "off until someone chooses");
        let on = org(json!({ "think_mode": "on", "reasoning_effort": "low" }));
        assert_eq!(engine.thinking(&on), (FeatureState::On, ThinkingBudget::Low));
        // One value is enough; the other one is the Engine's
        let engine = engine.merged_with(&json!({ "think_mode": "auto", "reasoning_effort": 256 })).unwrap();
        assert_eq!(engine.thinking(&org(json!({}))), (FeatureState::Auto, ThinkingBudget::Tokens(256)));
        assert_eq!(engine.thinking(&org(json!({ "reasoning_effort": "high" }))), (FeatureState::Auto, ThinkingBudget::High));
        // No effort can switch on what is off: the budget is zero, so a model that cannot leave its
        // thinking out closes it at once
        assert_eq!(engine.thinking(&org(json!({ "think_mode": "off" }))), (FeatureState::Off, ThinkingBudget::Tokens(0)));
        for bad in [json!({ "think_mode": "sometimes" }), json!({ "reasoning_effort": "lots" })] {
            assert!(engine.merged_with(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_settings_file_without_voice_loads_the_defaults() {
        let settings: crate::settings::ActiveUserSettings = serde_json::from_value(json!({})).unwrap();
        assert_eq!(settings.voice, VoiceSettings::default());
    }
}
