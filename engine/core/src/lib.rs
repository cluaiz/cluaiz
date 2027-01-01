//! 🧠 Cluaiz Core Engine Library (`engine/core`)
//! Provides centralized environment resolution, units, contracts, and cached settings.

pub mod agent_files;
pub mod delete;
pub mod embeddings;
pub mod env;
pub mod runtime_settings;
pub mod serving;
pub mod voice;
pub mod later;
pub mod settings;
pub mod units;
pub mod wire;
pub mod contracts;
pub mod chat;
pub mod tool_calls;
pub mod grammar;
pub mod prompts;
pub mod live;
pub mod media;
pub mod media_limits;
pub mod processing;
pub mod model_assets;
pub mod providers;

pub use agent_files::{AgentFiles, Loads, SkillMode, SourceLoads};
pub use delete::{check_bin, delete_path, delete_with, remove_once, remove_permanent, DeleteError, DeleteMode, DeleteSettings};
pub use embeddings::{EmbeddingProject, EmbeddingSearch, EmbeddingSettings, EmbeddingSource, EmbeddingSources};
pub use serving::{AccessLogMode, ArtifactSettings, AuthSettings, KeyStorage, OidcSettings, OpsSettings, RateLimitSettings, RateWindow, ServingSettings, check_windows, MAX_PICTURE_KB, MAX_SLOTS};
pub use voice::{OrgVoice, VoiceSettings};
pub use later::Later;
pub use env::{session_stem, EnvironmentManager, EnvironmentMode};
pub use settings::{
    Settings, ActiveUserSettings, SessionKvSettings, OptimizationControl, FeatureState, KvCacheQuantization, ContextShiftingMode,
    ContextSetting, SamplerDefaults, LlamaLoadParams, ThinkingBudget, ThinkingLimit, ThinkingPresets, ThinkingShare, AUTO_THINK_SECONDS, AUTO_THINK_FLOOR, THINK_GRACE_MAX, OnnxSettings, set_active_context, active_context_tokens, active_model_path,
    DEFAULT_SAFE_VRAM_BUFFER_GB, MIN_SAFE_VRAM_BUFFER_GB, DEFAULT_SAFE_RAM_BUFFER_GB, MIN_SAFE_RAM_BUFFER_GB,
};
pub use units::{BYTE, KIB, MIB, GIB, GIB_F64, MIB_F64, bytes_to_gb, bytes_to_gib, bytes_to_mib, gib_to_bytes, gib_to_gb, group_digits, mib_to_bytes};
pub use chat::{
    ChatEnvelope, ChatMessage, OutputConstraint, EARLIER_RESULT_NOTE, STEP_RESULT_NOTE, answer_reserve, oldest_earlier_result, SAME_RESULT_NOTE, shorten_a_step_result, oldest_steps_to_drop, oldest_turns_to_drop, room_to_keep, shift_discard, tokens_to_free,
};
pub use contracts::{UnifiedBackend, StreamingInference, StreamCallback, Modality, EngineError, EmbeddingDriver};

use std::sync::atomic::AtomicBool;

/// The Engine's version: `[workspace.package] version` in the root Cargo.toml, or the release's own
/// (`CLUAIZ_RELEASE_VERSION`, set by the release workflow, which checks they match). See build.rs
pub const VERSION: &str = env!("CLUAIZ_VERSION");
/// The release channel: `[workspace.metadata.cluaiz] channel` in the root Cargo.toml, such as
/// "pre-release", "alpha", "beta" or "stable"
pub const CHANNEL: &str = env!("CLUAIZ_CHANNEL");
/// The version as people see it: "0.2.0 (alpha)", or only "1.0.0" for a stable release
pub const VERSION_SHOWN: &str = env!("CLUAIZ_VERSION_SHOWN");

/// 🛑 Global Cancellation Signal for Graceful Interrupts
pub static GLOBAL_CANCEL_SIGNAL: AtomicBool = AtomicBool::new(false);
