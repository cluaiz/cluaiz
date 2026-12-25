//! The parameters of each `voice.*` method. Their comments are the public documentation.
use super::models::Settings;
use schemars::JsonSchema;
use serde::Deserialize;
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    /// An existing chat the caller may write to
    pub session_id: String,
    /// The project of that chat, when it has one
    pub project_id: Option<String>,
    /// The version of the voice protocol: 1
    pub version: u32,
    /// A new ID for each start. The same request again returns the same call
    pub request_id: String,
    /// The models, the voice and the language of the call
    pub settings: Settings,
    /// End your own open call on this chat and start this one: for a client that was reloaded
    #[serde(default)]
    pub take_over: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// The current epoch: `voice.pause` raises it
    pub epoch: u64,
    /// The packet number, from 1 in each epoch
    pub seq: u64,
    /// Mono PCM16LE at 16 kHz in base64: 512 to 4096 samples in steps of 512; the final packet may be
    /// shorter, or empty after other packets
    pub pcm_b64: String,
    /// The last packet of what was said: the turn starts
    #[serde(rename = "final")]
    pub end: bool,
    /// With the final packet: texts your app read aloud outside the call while this was recorded, or up to a
    /// second before. A recording that only repeats one of them is ignored. At most 8 of 4096 characters
    #[serde(default)]
    pub heard: Vec<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// As in the settings of `voice.start`
    pub update_after_ms: Option<u64>,
    /// As in the settings of `voice.start`. It counts from the next sentence that is made
    pub speed: Option<f32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Events {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// `next` of the last reply: events after it are returned (default 0)
    pub after: Option<u64>,
    /// The last chunk you have, with its `generation`: only later chunks are returned. Without it the
    /// unacknowledged chunks are sent again
    pub after_chunk: Option<u64>,
    /// The generation `after_chunk` belongs to; chunks of a newer one are returned from its first
    pub generation: Option<u64>,
    /// Most events in one reply, 1 to 64 (default 32)
    pub limit: Option<usize>,
    /// Wait this long for something new, up to 30000 (default 0)
    pub wait_ms: Option<u64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Played {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// The generation the chunk came with
    pub generation: u64,
    /// The chunk, in order
    pub chunk: u64,
    /// Samples of this chunk that were heard so far
    pub samples: usize,
    /// The whole chunk was heard
    pub complete: bool,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "VoiceStopReason")]
pub(super) enum StopReason {
    /// The user pressed stop
    Manual,
    /// The user started to speak
    Speech,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Interrupt {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// The number of this command, from 1: pause, resume and interrupt count together
    pub cmd: u64,
    /// A new ID for each command. The same command again returns its first answer
    pub request_id: String,
    /// The turn to stop
    pub turn: u64,
    /// The generation of that turn
    pub generation: u64,
    /// What stopped it
    pub reason: StopReason,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "VoicePauseReason")]
pub(super) enum PauseReason {
    Mute,
    DeviceLost,
    Transport,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Pause {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// The number of this command, from 1: pause, resume and interrupt count together
    pub cmd: u64,
    /// A new ID for each command. The same command again returns its first answer
    pub request_id: String,
    /// Why the microphone stopped
    pub reason: PauseReason,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Resume {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// The number of this command, from 1: pause, resume and interrupt count together
    pub cmd: u64,
    /// A new ID for each command. The same command again returns its first answer
    pub request_id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct End {
    /// From `voice.start`
    pub call_id: String,
    /// From `voice.start`
    pub lease_id: String,
    /// Accepted from clients that number every command; any number ends the call
    #[serde(rename = "cmd")]
    pub _cmd: Option<u64>,
    /// Accepted like `cmd`; a repeated end succeeds without it
    #[serde(rename = "request_id")]
    pub _request_id: Option<String>,
}
