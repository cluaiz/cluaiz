//! Embedding settings (`embeddings` in `config/settings.json`): which texts the Engine embeds, with
//! which model, how fast and how much RAM it may use, and how search ranks. Read by the session
//! store's embedding index (`agents/src/memory/embeddings.rs`), the background queue and the
//! `embeddings.*` CEP methods. Every limit is a setting; "auto" values follow the machine.

use serde::{Deserialize, Serialize};

/// One source's settings
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingSource {
    pub enabled: bool,
    /// Another embedding model id for this source; empty: the default model
    pub model: String,
}

impl EmbeddingSource {
    fn on() -> Self {
        Self { enabled: true, model: String::new() }
    }
}

impl Default for EmbeddingSource {
    fn default() -> Self {
        Self::on()
    }
}

/// The sources the Engine embeds
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingSources {
    /// User and assistant messages
    pub chat: EmbeddingSource,
    /// Compaction summaries
    pub summary: EmbeddingSource,
    /// Tool results (off by default: large, often noise)
    pub tool: EmbeddingSource,
    /// Saved notes
    pub note: EmbeddingSource,
    /// Project facts and rule files (AGENT.md, `.agents/*.md`, files of `project.include`)
    pub fact: EmbeddingSource,
    /// Messages of agents' sub-sessions
    pub agent: EmbeddingSource,
    /// Ingested documents
    pub document: EmbeddingSource,
}

impl Default for EmbeddingSources {
    fn default() -> Self {
        let on = EmbeddingSource::on();
        Self {
            chat: on.clone(),
            summary: on.clone(),
            tool: EmbeddingSource { enabled: false, model: String::new() },
            note: on.clone(),
            fact: on.clone(),
            agent: on.clone(),
            document: on,
        }
    }
}

/// Which project files are embedded as facts
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingProject {
    /// Globs from the project root
    pub include: Vec<String>,
    /// Larger files are skipped
    pub max_file_kb: u64,
    /// Minutes between two reads of the projects' files by the background queue
    pub scan_minutes: u64,
}

impl Default for EmbeddingProject {
    fn default() -> Self {
        Self {
            include: ["AGENT.md", "AGENTS.md", ".agents/**/*.md", "README.md", "docs/**/*.md"].map(String::from).to_vec(),
            max_file_kb: 256,
            scan_minutes: 10,
        }
    }
}

/// How search ranks
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingSearch {
    /// Results returned when a call names no number
    pub k: usize,
    /// Lowest cosine similarity a result may have
    pub min_score: f32,
    /// RAM the loaded indexes may keep between searches, in MiB ("auto" machines: see `small`)
    pub cache_mb: u64,
    /// Ask the store to search when it can (pgvector, a plugin); the Engine searches when it cannot
    pub backend_native: bool,
}

impl Default for EmbeddingSearch {
    fn default() -> Self {
        Self { k: 8, min_score: 0.3, cache_mb: 256, backend_native: false }
    }
}

/// Embedding settings
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingSettings {
    pub enabled: bool,
    /// The default embedding model: "auto" (the installed embedding model, first by id) or a model id
    pub model: String,
    pub sources: EmbeddingSources,
    /// Longest chunk in characters (about 512 tokens at 4 characters a token)
    pub chunk_chars: usize,
    /// Characters a chunk repeats from the end of the one before
    pub overlap_chars: usize,
    /// "auto" (idle on a small machine, always otherwise), "idle" (only when no chat request ran
    /// for `idle_after_seconds`) or "always"
    pub mode: String,
    pub idle_after_seconds: u64,
    /// Texts embedded in one call (a small machine uses at most `small_batch_size`)
    pub batch_size: usize,
    pub small_batch_size: usize,
    /// "auto" (the planner decides), "cpu" or "gpu"
    pub device: String,
    /// Texts embedded per minute at most (0: no limit; a small machine uses `small_max_texts_per_minute`)
    pub max_texts_per_minute: u32,
    pub small_max_texts_per_minute: u32,
    /// Text the queue holds in RAM for one batch, in MiB
    pub max_ram_mb: u64,
    /// A machine with at most this much RAM is small, in GiB
    pub small_ram_gb: f64,
    /// Share of a source's texts the new model must have embedded before search uses it
    pub switch_at_coverage: f32,
    /// "f16b64" (default) or "f32b64"
    pub encoding: String,
    /// Vectors are scaled to length 1 before they are written
    pub normalise: bool,
    pub project: EmbeddingProject,
    pub search: EmbeddingSearch,
}

impl Default for EmbeddingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            model: "auto".into(),
            sources: EmbeddingSources::default(),
            chunk_chars: 2_000,
            overlap_chars: 200,
            mode: "auto".into(),
            idle_after_seconds: 20,
            batch_size: 8,
            small_batch_size: 4,
            device: "auto".into(),
            max_texts_per_minute: 600,
            small_max_texts_per_minute: 120,
            max_ram_mb: 64,
            small_ram_gb: 4.0,
            switch_at_coverage: 0.95,
            encoding: "f16b64".into(),
            normalise: true,
            project: EmbeddingProject::default(),
            search: EmbeddingSearch::default(),
        }
    }
}

impl EmbeddingSettings {
    /// A partial update (only the keys a client changed, nested objects merged); unknown keys and
    /// bad values are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        fn merge(base: &mut serde_json::Value, patch: &serde_json::Value) {
            match (base, patch) {
                (serde_json::Value::Object(base), serde_json::Value::Object(patch)) => {
                    for (key, value) in patch {
                        merge(base.entry(key.clone()).or_insert(serde_json::Value::Null), value);
                    }
                }
                (base, patch) => *base = patch.clone(),
            }
        }
        if !patch.is_object() {
            return Err("embeddings settings update must be a JSON object".into());
        }
        let mut merged = serde_json::to_value(self).map_err(|e| e.to_string())?;
        merge(&mut merged, patch);
        let settings: Self = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        settings.check()?;
        Ok(settings)
    }

    /// Values a setting may not take
    pub fn check(&self) -> Result<(), String> {
        let one_of = |name: &str, value: &str, allowed: &[&str]| {
            if allowed.contains(&value) { Ok(()) } else { Err(format!("{name} must be one of {}", allowed.join(", "))) }
        };
        one_of("mode", &self.mode, &["auto", "idle", "always"])?;
        one_of("device", &self.device, &["auto", "cpu", "gpu"])?;
        one_of("encoding", &self.encoding, &["f16b64", "f32b64"])?;
        if self.chunk_chars < 64 || self.overlap_chars * 2 > self.chunk_chars {
            return Err("chunk_chars must be at least 64 and overlap_chars at most half of it".into());
        }
        if self.batch_size == 0 || self.small_batch_size == 0 {
            return Err("batch sizes must be at least 1".into());
        }
        if !(0.0..=1.0).contains(&self.switch_at_coverage) || !(-1.0..=1.0).contains(&self.search.min_score) {
            return Err("switch_at_coverage must be 0 to 1 and search.min_score -1 to 1".into());
        }
        Ok(())
    }

    /// Whether a machine with `ram_gb` of RAM is small for these settings
    pub fn is_small(&self, ram_gb: f64) -> bool {
        ram_gb > 0.0 && ram_gb <= self.small_ram_gb
    }

    /// The queue's batch size, rate and idle-only flag on a machine with `ram_gb` of RAM
    pub fn pace(&self, ram_gb: f64) -> (usize, u32, bool) {
        let small = self.is_small(ram_gb);
        let idle = match self.mode.as_str() {
            "idle" => true,
            "always" => false,
            _ => small,
        };
        if small {
            (self.batch_size.min(self.small_batch_size), limit_min(self.max_texts_per_minute, self.small_max_texts_per_minute), idle)
        } else {
            (self.batch_size, self.max_texts_per_minute, idle)
        }
    }
}

/// The smaller of two rates where 0 is no limit
fn limit_min(a: u32, b: u32) -> u32 {
    match (a, b) {
        (0, b) => b,
        (a, 0) => a,
        (a, b) => a.min(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe_and_patches_merge_and_are_checked() {
        let settings = EmbeddingSettings::default();
        settings.check().unwrap();
        assert!(!settings.sources.tool.enabled && settings.sources.chat.enabled);
        assert_eq!(settings.pace(2.0), (4, 120, true));
        assert_eq!(settings.pace(16.0), (8, 600, false));
        let patched = settings.merged_with(&serde_json::json!({ "sources": { "tool": { "enabled": true } }, "mode": "always" })).unwrap();
        assert!(patched.sources.tool.enabled && patched.sources.chat.enabled);
        assert_eq!(patched.pace(2.0).2, false);
        assert!(settings.merged_with(&serde_json::json!({ "mode": "sometimes" })).is_err());
        assert!(settings.merged_with(&serde_json::json!({ "nope": 1 })).is_err());
        let parsed: EmbeddingSettings = serde_json::from_str(r#"{"sources":{"fact":{"model":"big"}}}"#).unwrap();
        assert_eq!((parsed.sources.fact.model.as_str(), parsed.sources.fact.enabled, parsed.chunk_chars), ("big", true, 2_000));
    }
}
