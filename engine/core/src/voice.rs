//! Voice call settings (`voice` in `config/settings.json`): how many calls may be open, how long a
//! silent client keeps one, how long the models may take, how much a model thinks before a spoken
//! answer, how much of an answer is spoken, and how long `work.start` requests are remembered. Read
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
}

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
        let checks: [(&str, u64, RangeInclusive<u64>); 8] = [
            ("max_calls", s.max_calls as u64, 1..=10_000),
            ("max_calls_per_user", s.max_calls_per_user as u64, 1..=s.max_calls as u64),
            // Longer than the longest wait of `voice.events` (30 s), or a waiting client loses its call
            ("lease_seconds", s.lease_seconds, 40..=3600),
            ("turn_seconds", s.turn_seconds, 5..=3600),
            ("max_spoken_characters", s.max_spoken_characters as u64, 1..=65_536),
            ("remembered_jobs_per_user", s.remembered_jobs_per_user as u64, 1..=s.remembered_jobs as u64),
            ("remembered_jobs", s.remembered_jobs as u64, 1..=100_000),
            // A background job and its answer live one hour, so a longer memory would name jobs that are gone
            ("remember_jobs_seconds", s.remember_jobs_seconds, 60..=3600),
        ];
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
        let s = base.merged_with(&json!({ "max_calls": 2, "max_calls_per_user": 2 })).unwrap();
        assert_eq!((s.max_calls, s.max_calls_per_user, s.turn_seconds), (2, 2, 180));
        for bad in [
            json!({ "max_calls": 0 }), json!({ "max_calls": 3 }), json!({ "max_calls_per_user": 33 }), json!({ "lease_seconds": 30 }),
            json!({ "turn_seconds": 0 }), json!({ "max_spoken_characters": 0 }), json!({ "remembered_jobs": 1 }),
            json!({ "remember_jobs_seconds": 1 }), json!({ "remember_jobs_seconds": 3601 }), json!({ "unknown": 2 }), json!(3),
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
