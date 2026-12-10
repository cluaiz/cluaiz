//! Model providers: other services with an OpenAI-compatible API that the Engine can send a chat
//! to. `config/providers.json` lists them; a model is named `<provider>/<model>`, such as
//! `myapi/model-name`. Every provider speaks the OpenAI Chat Completions format for now.
//!
//! A key is read from the environment variable named in `api_key_env` (the Engine also reads
//! `config/.env`), or from `api_key` in the file. Keys are never logged or shown in full.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Request format: OpenAI Chat Completions (`POST {base_url}/chat/completions`), the default
pub const OPENAI: &str = "openai";
/// Request format: Anthropic Messages (`POST {base_url}/messages`; on Vertex AI, `:streamRawPredict`)
pub const ANTHROPIC: &str = "anthropic";

/// Context used when neither the file nor the provider names one
pub const DEFAULT_CONTEXT: u32 = 32_768;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Providers {
    #[serde(default)]
    pub providers: BTreeMap<String, Provider>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Provider {
    /// Request format: "openai" (the default) or "anthropic". Anthropic's own URLs are told
    /// from the base URL, so "openai" there still means the Anthropic format.
    #[serde(rename = "type", default = "openai_type")]
    pub kind: String,
    /// Such as `https://api.example.com/v1`; the Engine adds `/chat/completions` and `/models`
    pub base_url: String,
    /// Name of the environment variable that holds the key, such as `MYAPI_KEY`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    /// The key itself, when it is kept in this file
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Models with their context size. Other models of the provider can be used too.
    #[serde(default)]
    pub models: BTreeMap<String, ProviderModel>,
    /// How this provider differs from the OpenAI format, when the Engine does not tell it from
    /// the URL (`api/src/providers/compat.rs` detects the known ones; each field set here wins)
    #[serde(default, skip_serializing_if = "Compat::is_empty")]
    pub compat: Compat,
    /// How the key is sent: "bearer" (`Authorization: Bearer`), "api-key" (Azure),
    /// "x-api-key" (Anthropic, Claude in Amazon Bedrock), "google" (a Google Cloud access token
    /// from Application Default Credentials or gcloud; no key), "aws" (AWS credentials, each
    /// request signed), "azure" (a Microsoft Entra ID token), or "none". Unset, the base URL
    /// decides (`api/src/providers/http.rs`): Bedrock and Azure URLs without a key use their sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
    /// Headers sent with every request, such as `anthropic-version` or OpenRouter's `HTTP-Referer`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

/// A provider's differences from the OpenAI Chat Completions format. Every field is optional:
/// unset, the Engine's detection from the base URL decides.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Compat {
    /// How thinking is turned on and off, and shown: "openai" (`reasoning_effort`), "gemini",
    /// "qwen" (`enable_thinking`), "qwen-template" (`chat_template_kwargs`), "zai" and
    /// "deepseek" (`thinking.type`), "openrouter" (`reasoning.effort`), "together"
    /// (`reasoning.enabled`), or "none" (nothing is sent)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    /// Whether `reasoning_effort` is taken
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<bool>,
    /// The answer limit's field: "max_tokens" or "max_completion_tokens"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens_field: Option<String>,
    /// Whether `stream_options.include_usage` is taken
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_in_stream: Option<bool>,
    /// Whether an assistant message with calls needs `reasoning_content` (DeepSeek)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content_on_calls: Option<bool>,
    /// The form tool call ids must have: "any", or "alnum9" (nine letters and digits, Mistral)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_ids: Option<String>,
    /// Whether an assistant message with calls needs "" instead of a null `content`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_not_null: Option<bool>,
    /// Whether the Anthropic Messages request marks its stable start for prompt caching
    /// (`cache_control`); default on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache: Option<bool>,
}

impl Compat {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProviderModel {
    /// Context size in tokens
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u32>,
    /// What the model does, as the Engine's model categories: "chat" (the default), "embedding",
    /// "tts" (text to speech) or "stt" (speech to text)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Catalogue data and model defaults. It cannot change the upstream destination or credentials.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

/// The kinds a provider's model can have, as the Engine's model categories, with the route each uses
pub const KINDS: [(&str, &str); 4] = [
    ("chat", "/v1/chat/completions"),
    ("embedding", "/v1/embeddings"),
    ("tts", "/v1/audio/speech"),
    ("stt", "/v1/audio/transcriptions"),
];

/// Cloud defaults for explicit media API calls. The embedding slot used by local memory is separate.
pub const MEDIA_SLOTS: [(&str, &str, &str); 3] = [
    ("cloud_embed_slot", "embedding", "available_cloud_embedding_models"),
    ("tts_slot", "tts", "available_cloud_tts_models"),
    ("stt_slot", "stt", "available_cloud_stt_models"),
];

/// `kind` when it is one of `KINDS`
pub fn valid_kind(kind: &str) -> bool {
    KINDS.iter().any(|(k, _)| *k == kind)
}

fn openai_type() -> String {
    OPENAI.to_string()
}

/// A model of a provider, chosen by its full name
#[derive(Debug, Clone)]
pub struct Target {
    /// The provider's name in providers.json
    pub provider: String,
    pub config: Provider,
    /// The model id the provider knows, such as `qwen/qwen3-32b`
    pub model: String,
}

impl Target {
    /// `<provider>/<model>`
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }

    /// The context size of this model: from the file, else the default
    pub fn context(&self) -> u32 {
        self.config.models.get(&self.model).and_then(|m| m.context).unwrap_or(DEFAULT_CONTEXT)
    }

    /// The kind providers.json gives this model; None when it is not listed or has none
    pub fn listed_kind(&self) -> Option<&str> {
        self.config.models.get(&self.model).and_then(|m| m.kind.as_deref())
    }

    /// An error when providers.json lists this model as another kind than `wanted`: such as an
    /// embedding model sent to the chat route. A model without a kind fits every route.
    pub fn check_kind(&self, wanted: &str) -> Result<(), String> {
        match self.listed_kind() {
            Some(kind) if kind != wanted => {
                let route = KINDS.iter().find(|(k, _)| *k == kind).map(|(_, r)| *r).unwrap_or("its own route");
                Err(format!("{} is listed with kind \"{kind}\" in providers.json: use it with {route}", self.full_name()))
            }
            _ => Ok(()),
        }
    }
}

impl Providers {
    /// Defaults must refer to a saved model with an explicit matching kind.
    pub fn media_default(&self, name: &str, kind: &str) -> Option<Target> {
        self.find(name).filter(|target| target.listed_kind() == Some(kind))
    }
    pub fn path() -> PathBuf {
        crate::EnvironmentManager::current().config_dir().join("providers.json")
    }

    /// The file, or no providers when it is missing; an unreadable file is an error
    pub fn load() -> Result<Self, String> {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) if text.trim().is_empty() => Ok(Self::default()),
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The file, or no providers when it cannot be read (logged once per call)
    pub fn load_or_empty() -> Self {
        Self::load().unwrap_or_else(|error| {
            tracing::warn!("providers.json ignored: {error}");
            Self::default()
        })
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_at(&Self::path())
    }

    fn save_at(&self, path: &std::path::Path) -> Result<(), String> {
        static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let suffix = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("json.{}.{suffix}.tmp", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // A key may be in the file. Keep the temporary file private from creation on Unix.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary).map_err(|error| format!("{}: {error}", path.display()))?;
        let write = file.write_all(text.as_bytes()).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = write.and_then(|_| std::fs::rename(&temporary, path)) {
            let _ = std::fs::remove_file(temporary);
            return Err(format!("{}: {error}", path.display()));
        }
        Ok(())
    }

    /// `<provider>/<model>` when `<provider>` is in the file and a model follows the slash
    pub fn find(&self, name: &str) -> Option<Target> {
        let (provider, model) = name.split_once('/')?;
        let config = self.providers.get(provider)?;
        let model = model.trim();
        if model.is_empty() {
            return None;
        }
        Some(Target { provider: provider.to_string(), config: config.clone(), model: model.to_string() })
    }

    /// Every listed model as its full name, with its context size and kind ("chat" when none)
    pub fn listed_models(&self) -> Vec<(String, u32, String)> {
        self.providers
            .iter()
            .flat_map(|(name, provider)| {
                provider.models.iter().map(move |(model, info)| {
                    (format!("{name}/{model}"), info.context.unwrap_or(DEFAULT_CONTEXT), info.kind.clone().unwrap_or_else(|| "chat".into()))
                })
            })
            .collect()
    }
}

/// A provider name: letters, digits, `-` and `_` (it is the first part of a model name)
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Provider {
    pub fn new(base_url: &str) -> Self {
        Self { kind: OPENAI.to_string(), base_url: base_url.trim().trim_end_matches('/').to_string(), api_key_env: None, api_key: None, models: BTreeMap::new(), compat: Compat::default(), auth: None, headers: BTreeMap::new() }
    }

    /// `{base_url}/chat/completions`
    pub fn chat_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }

    /// `{base_url}/models`
    pub fn models_url(&self) -> String {
        format!("{}/models", self.base_url.trim_end_matches('/'))
    }

    /// The key: from the environment variable when one is named, else from the file. None when
    /// the provider needs none (a server on this computer). Err names the missing variable.
    pub fn key(&self) -> Result<Option<String>, String> {
        if let Some(var) = self.api_key_env.as_deref().filter(|v| !v.is_empty()) {
            return match env_value(var) {
                Some(value) => Ok(Some(value)),
                None => Err(format!(
                    "the environment variable {var} is not set: set it, or add `{var}=<key>` to {}",
                    crate::EnvironmentManager::current().env_file_path().display()
                )),
            };
        }
        Ok(self.api_key.clone().filter(|k| !k.trim().is_empty()))
    }

    /// The platform sign-in used instead of a key, when there is one: providers.json's `auth`, else
    /// the URL (Vertex AI always; Amazon Bedrock and Azure when no key is set). The same rule as
    /// `Auth::of` in `api/src/providers/http.rs`.
    pub fn sign_in(&self) -> Option<&'static str> {
        let url = self.base_url.to_ascii_lowercase();
        let has_key = self.api_key_env.as_deref().is_some_and(|v| !v.trim().is_empty()) || self.api_key.as_deref().is_some_and(|k| !k.trim().is_empty());
        match self.auth.as_deref().map(|a| a.trim().to_ascii_lowercase()).as_deref() {
            Some("google") | Some("gcloud") => Some("Google Cloud sign-in"),
            Some("aws") | Some("sigv4") => Some("AWS credentials"),
            Some("azure") | Some("entra") => Some("Microsoft Entra sign-in"),
            Some(_) => None,
            None if url.contains("aiplatform.googleapis.com") => Some("Google Cloud sign-in"),
            None if !has_key && (url.contains(".amazonaws.com") || url.contains(".api.aws")) => Some("AWS credentials"),
            None if !has_key && (url.contains(".openai.azure.com") || url.contains(".cognitiveservices.azure.com") || url.contains(".services.ai.azure.com")) => Some("Microsoft Entra sign-in"),
            None => None,
        }
    }

    /// Where the key comes from, without the key: "env MYAPI_KEY", "file sk-a…a1b2" or "none"
    pub fn key_source(&self) -> String {
        if let Some(sign_in) = self.sign_in() {
            return sign_in.to_string();
        }
        if let Some(var) = self.api_key_env.as_deref().filter(|v| !v.is_empty()) {
            let set = env_value(var).is_some();
            return format!("env {var}{}", if set { "" } else { " (not set)" });
        }
        match self.api_key.as_deref().filter(|k| !k.trim().is_empty()) {
            Some(key) => format!("file {}", mask(key)),
            None => "none".to_string(),
        }
    }
}

/// A variable from the environment, else from `config/.env` of the Cluaiz folder in use (also when
/// CLUAIZ_HOME names it)
fn env_value(var: &str) -> Option<String> {
    if let Some(value) = std::env::var(var).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        return Some(value);
    }
    let text = std::fs::read_to_string(crate::EnvironmentManager::current().env_file_path()).ok()?;
    text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        let value = value.trim().trim_matches('"').trim_matches('\'');
        (key.trim() == var && !value.is_empty()).then(|| value.to_string())
    })
}

/// A key as people may see it: the first 4 and last 4 characters
pub fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 12 {
        return format!("…{}", chars[chars.len().saturating_sub(2)..].iter().collect::<String>());
    }
    format!("{}…{}", chars[..4].iter().collect::<String>(), chars[chars.len() - 4..].iter().collect::<String>())
}

/// `text` with every copy of `key` replaced by its masked form (for error messages)
pub fn redact(text: &str, key: Option<&str>) -> String {
    match key.filter(|k| k.len() >= 8) {
        Some(key) => text.replace(key, &mask(key)),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_save_replaces_existing_file() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-provider-save-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let file = dir.join("providers.json");
        let result = (|| {
            let mut providers = Providers::default();
            providers.save_at(&file).map_err(anyhow::Error::msg)?;
            providers.providers.insert("demo".into(), Provider::new("https://example.com/v1"));
            providers.save_at(&file).map_err(anyhow::Error::msg)?;
            let saved: Providers = serde_json::from_slice(&std::fs::read(&file)?)?;
            assert!(saved.providers.contains_key("demo"));
            assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
            Ok(())
        })();
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_dir(dir);
        result
    }

    #[test]
    fn test_provider_media_default_requires_saved_matching_kind() -> Result<(), serde_json::Error> {
        let providers: Providers = serde_json::from_str(r#"{"providers":{"demo":{"base_url":"https://example.com/v1","models":{"speech":{"kind":"tts","metadata":{"inputs":["text"],"outputs":["audio"]}},"older":{"context":8192}}}}}"#)?;
        assert!(providers.media_default("demo/speech", "tts").is_some());
        assert!(providers.media_default("demo/speech", "chat").is_none());
        assert!(providers.media_default("demo/older", "tts").is_none());
        assert!(providers.media_default("demo/missing", "tts").is_none());
        let encoded = serde_json::to_value(providers)?;
        assert_eq!(encoded.pointer("/providers/demo/models/speech/metadata/outputs/0").and_then(serde_json::Value::as_str), Some("audio"));
        Ok(())
    }

    fn sample() -> Providers {
        let mut providers = Providers::default();
        let mut groq = Provider::new("https://api.groq.com/openai/v1/");
        groq.api_key_env = Some("CLUAIZ_TEST_NO_SUCH_KEY".into());
        groq.models.insert("qwen/qwen3-32b".into(), ProviderModel { context: Some(131_072), ..ProviderModel::default() });
        providers.providers.insert("groq".into(), groq);
        providers.providers.insert("ollama".into(), Provider::new("http://localhost:11434/v1"));
        providers
    }

    #[test]
    fn a_full_name_finds_the_provider_and_keeps_the_rest_as_the_model() {
        let providers = sample();
        let target = providers.find("groq/qwen/qwen3-32b").unwrap();
        assert_eq!(target.provider, "groq");
        assert_eq!(target.model, "qwen/qwen3-32b");
        assert_eq!(target.context(), 131_072);
        assert_eq!(target.config.chat_url(), "https://api.groq.com/openai/v1/chat/completions");
        // A model the file does not list still works, with the default context
        assert_eq!(providers.find("ollama/qwen3:8b").unwrap().context(), DEFAULT_CONTEXT);
        // A kind is checked only when the file gives one
        assert!(target.check_kind("embedding").is_ok());
        let mut whisper = providers.find("groq/whisper-large-v3").unwrap();
        whisper.config.models.insert("whisper-large-v3".into(), ProviderModel { kind: Some("stt".into()), ..ProviderModel::default() });
        assert!(whisper.check_kind("stt").is_ok());
        assert!(whisper.check_kind("chat").unwrap_err().contains("/v1/audio/transcriptions"));
        assert!(valid_kind("tts") && !valid_kind("speech"));
        // Not a provider: a local or Hugging Face id
        assert!(providers.find("unsloth/Qwen3-4B-GGUF").is_none());
        assert!(providers.find("groq/").is_none());
        assert!(providers.find("qwen3-4b").is_none());
    }

    #[test]
    fn the_file_round_trips_and_type_defaults_to_openai() {
        let text = r#"{"providers":{"groq":{"base_url":"https://api.groq.com/openai/v1","api_key_env":"GROQ_API_KEY"}}}"#;
        let providers: Providers = serde_json::from_str(text).unwrap();
        assert_eq!(providers.providers["groq"].kind, OPENAI);
        let back: Providers = serde_json::from_str(&serde_json::to_string(&providers).unwrap()).unwrap();
        assert_eq!(back.providers["groq"], providers.providers["groq"]);
    }

    #[test]
    fn keys_are_never_shown_in_full() {
        let key = "gsk_abcdefghijklmnopqrstuvwxyz123456";
        assert_eq!(mask(key), "gsk_…3456");
        assert!(!redact(&format!("bad key {key}"), Some(key)).contains("abcdefgh"));
        let mut provider = Provider::new("https://x/v1");
        provider.api_key = Some(key.into());
        assert_eq!(provider.key_source(), "file gsk_…3456");
        assert_eq!(Provider::new("https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1").key_source(), "AWS credentials");
        assert_eq!(Provider::new("https://res.openai.azure.com/openai/v1").key_source(), "Microsoft Entra sign-in");
        assert_eq!(Provider::new("https://aiplatform.googleapis.com/v1/projects/p/locations/global/endpoints/openapi").key_source(), "Google Cloud sign-in");
        assert_eq!(provider.key().unwrap().as_deref(), Some(key));
    }

    #[test]
    fn a_missing_variable_is_named() {
        let providers = sample();
        let error = providers.providers["groq"].key().unwrap_err();
        assert!(error.contains("CLUAIZ_TEST_NO_SUCH_KEY"));
        assert_eq!(providers.providers["ollama"].key().unwrap(), None);
        assert!(valid_name("open-router_1") && !valid_name("a/b") && !valid_name(""));
    }
}
