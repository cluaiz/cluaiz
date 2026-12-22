//! Settings of the saved KV cache (`kv`) and of the ONNX engine (`onnx`) in `config/settings.json`;
//! `settings.rs` holds them with the other sections.

use serde::{Deserialize, Serialize};

/// A session's KV cache on disk (llama-server `--slot-save-path`, managed per session). After every
/// answer the engine saves the session's KV cache in the session's folder (`kv/`); when that session
/// is continued later (after another one, a model reload or a restart) it is restored instead of
/// processing the whole history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionKvSettings {
    #[serde(default = "SessionKvSettings::default_enabled")]
    pub enabled: bool,
    /// Disk the saved KV caches may use; the least recently used ones are deleted first
    #[serde(default = "SessionKvSettings::default_max_disk_gb")]
    pub max_disk_gb: f64,
    /// Saved KV caches unused for this many days are deleted (0 = kept until the disk limit)
    #[serde(default = "SessionKvSettings::default_max_age_days")]
    pub max_age_days: u32,
}

impl SessionKvSettings {
    fn default_enabled() -> bool {
        true
    }
    fn default_max_disk_gb() -> f64 {
        5.0
    }
    fn default_max_age_days() -> u32 {
        30
    }
}

impl Default for SessionKvSettings {
    fn default() -> Self {
        Self {
            enabled: Self::default_enabled(),
            max_disk_gb: Self::default_max_disk_gb(),
            max_age_days: Self::default_max_age_days(),
        }
    }
}

/// ONNX Runtime session settings. Every field is read by the ONNX engine (engine/onnx).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OnnxSettings {
    /// -1 = GPU when available, 0 = CPU only
    #[serde(default = "OnnxSettings::default_n_gpu_layers")]
    pub n_gpu_layers: i32,
    /// 0 = ONNX Runtime decides
    #[serde(default)]
    pub intra_op_num_threads: usize,
    #[serde(default = "OnnxSettings::default_true")]
    pub enable_cpu_mem_arena: bool,
    /// 0 = no limit
    #[serde(default)]
    pub gpu_mem_limit_bytes: usize,
    #[serde(default = "OnnxSettings::default_arena_strategy")]
    pub arena_extend_strategy: String,
    #[serde(default)]
    pub use_deterministic_compute: bool,
}

impl OnnxSettings {
    fn default_n_gpu_layers() -> i32 { -1 }
    fn default_true() -> bool { true }
    fn default_arena_strategy() -> String { "kNextPowerOfTwo".to_string() }

    /// Applies a partial update (only the keys a client changed); unknown keys are an error.
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let patch = patch.as_object().ok_or("ONNX settings update must be a JSON object")?;
        let mut merged = serde_json::to_value(self).map_err(|e| e.to_string())?;
        if let Some(fields) = merged.as_object_mut() {
            for (key, value) in patch {
                fields.insert(key.clone(), value.clone());
            }
        }
        serde_json::from_value(merged).map_err(|e| e.to_string())
    }
}

impl Default for OnnxSettings {
    fn default() -> Self {
        Self {
            n_gpu_layers: Self::default_n_gpu_layers(),
            intra_op_num_threads: 0,
            enable_cpu_mem_arena: true,
            gpu_mem_limit_bytes: 0,
            arena_extend_strategy: Self::default_arena_strategy(),
            use_deterministic_compute: false,
        }
    }
}
