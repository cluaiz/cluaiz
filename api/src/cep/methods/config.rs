//! `config.*`: the saved settings, by section (`gguf`, `onnx`, `optimization`, `context`,
//! `storage`, `kv`, `engine`, `voice`, `agent_files`…).
//!
//! `config.set` changes only the fields it is given and answers with the section as saved.

use crate::cep::CallCtx;
use crate::handlers::chat::context_plan;
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use cluaiz_core::Settings;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Section {
    /// llama.cpp loading and the default samplers
    Gguf,
    /// ONNX Runtime: execution provider, device, threads
    Onnx,
    /// Context window, KV cache type, mmap, think mode…
    Optimization,
    /// The context runtime planner's policy
    Context,
    /// Temporary media cleanup
    Storage,
    /// How files and folders are deleted (`bin` or `permanent`)
    Delete,
    /// Saved KV cache per chat: enabled, disk and age limits
    Kv,
    /// permission.json: model slots, API port and host, authentication, agent security mode
    Engine,
    /// What the Engine embeds, with which model, the background queue's limits and search
    Embeddings,
    /// How chat turns wait for the loaded model: queue sizes and wait time
    Serving,
    /// Voice calls and their background jobs: how many, how long they are kept, how much is spoken
    Voice,
    /// API access: how many keys, how keys are stored, rate limits, the access log, alerts, App access, OpenID Connect
    Auth,
    /// Operations: the Prometheus `/metrics` route on or off
    Ops,
    /// Things the AI made: days in Trash, versions kept, largest file
    Artifacts,
    /// agent_files.json: which CLUAIZ.md, AGENTS.md, rules and skills a chat gets, and when
    AgentFiles,
}

const SECTIONS: [Section; 15] = [Section::Gguf, Section::Onnx, Section::Optimization, Section::Context, Section::Storage, Section::Delete, Section::Kv, Section::Engine, Section::Embeddings, Section::Serving, Section::Voice, Section::Auth, Section::Ops, Section::Artifacts, Section::AgentFiles];

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::Gguf => "gguf",
            Section::Onnx => "onnx",
            Section::Optimization => "optimization",
            Section::Context => "context",
            Section::Storage => "storage",
            Section::Delete => "delete",
            Section::Kv => "kv",
            Section::Engine => "engine",
            Section::Embeddings => "embeddings",
            Section::Serving => "serving",
            Section::Voice => "voice",
            Section::Auth => "auth",
            Section::Ops => "ops",
            Section::Artifacts => "artifacts",
            Section::AgentFiles => "agent_files",
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Get {
    /// One section; all of them when absent
    #[serde(default)]
    section: Option<Section>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Set {
    /// The section to change
    section: Section,
    /// Only the fields to change
    patch: Value,
}

/// GGUF page. llama.cpp meanings: n_gpu_layers -1 = Auto, n_ctx 0 = Auto / -1 = Max.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct GgufPatch {
    n_gpu_layers: Option<i32>,
    n_ctx: Option<i64>,
    no_mmap: Option<bool>,
    batch_size: Option<u32>,
    ubatch_size: Option<u32>,
    think_mode: Option<cluaiz_core::FeatureState>,
    samplers: Option<GgufSamplers>,
}

/// Default samplers; null = the model's own default (then llama.cpp's)
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct GgufSamplers {
    temp: Option<f32>,
    top_p: Option<f32>,
    top_k: Option<i32>,
    min_p: Option<f32>,
    presence_penalty: Option<f32>,
    frequency_penalty: Option<f32>,
    repeat_penalty: Option<f32>,
    seed: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoragePatch {
    cleanup_policy: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KvPatch {
    enabled: Option<bool>,
    max_disk_gb: Option<f64>,
    max_age_days: Option<u32>,
}

fn bad_patch(section: Section, e: impl std::fmt::Display) -> CepError {
    CepError::invalid_params(format!("Invalid {} setting: {e}", section.name()), vec![json!({ "path": "patch", "message": e.to_string() })], None)
}

fn save_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("settings_not_saved", format!("Settings could not be saved: {e}"))
}

/// The section as saved. For gguf: the saved values, null = automatic (not the resolved defaults,
/// so saving the page back never turns "automatic" into fixed numbers).
async fn section_value(ctx: &CallCtx, section: Section) -> Value {
    let settings = Settings::current();
    match section {
        Section::Gguf => {
            let opt = &settings.optimization;
            json!({
                "n_gpu_layers": opt.n_gpu_layers.unwrap_or(-1),
                "n_ctx": opt.context_setting().to_llama_n_ctx(),
                "no_mmap": opt.use_mmap.map(|m| !m),
                "batch_size": opt.batch_size,
                "ubatch_size": opt.ubatch_size,
                "think_mode": opt.think_mode,
                "samplers": settings.samplers
            })
        }
        Section::Onnx => json!(settings.onnx),
        Section::Optimization => json!(settings.optimization),
        Section::Context => json!(settings.context),
        Section::Storage => json!({ "cleanup_policy": settings.storage_cleanup_policy }),
        Section::Delete => json!(settings.delete),
        Section::Kv => json!(settings.kv),
        Section::Embeddings => json!(settings.embeddings),
        Section::Serving => json!(settings.serving),
        Section::Voice => json!(settings.voice),
        Section::Auth => json!(settings.auth),
        Section::Ops => json!(settings.ops),
        Section::Artifacts => json!(settings.artifacts),
        // What is in use: the defaults while the file has a mistake (`workspace.index` names it)
        Section::AgentFiles => json!(cluaiz_core::AgentFiles::load().unwrap_or_default()),
        Section::Engine => {
            let providers = cluaiz_core::providers::Providers::load().ok();
            let schema = clear_missing_slots(ctx, providers.as_ref()).await;
            // The port this server listens on: CLUAIZ_PORT wins over the saved value for one run, and a
            // client connects to the port in this reply. The saved value is never changed here.
            let live_port = crate::api_port(&schema);
            let mut engine = json!(schema);
            if let Some(providers) = providers {
                let models = providers.listed_models();
                for (_, kind, field) in cluaiz_core::providers::MEDIA_SLOTS {
                    engine[field] = json!(models.iter().filter(|(_, _, model_kind)| model_kind == kind)
                        .map(|(id, _, _)| id).collect::<Vec<_>>());
                }
            }
            // Names and hints only: any key with the read scope can call `config.get`
            engine["api_auth"] = json!(schema.api_auth.shown());
            engine["api_port"] = json!(live_port);
            engine["saved_api_port"] = json!(schema.api_port);
            engine["max_attachment_bytes"] = json!(settings.media.limits.max_input_bytes());
            // The values of agent_security_mode and what each does, so a settings screen shows these rules
            engine["security_modes"] = json!(cluaiz_security::SECURITY_MODES);
            engine
        }
    }
}

/// Model slots that point at a model no longer installed (deleted by hand or unregistered) are
/// emptied and saved, so the settings never name a model that is gone
async fn clear_missing_slots(ctx: &CallCtx, providers: Option<&cluaiz_core::providers::Providers>) -> cluaiz_security::PermissionSchema {
    let installed = cluaiz_models::registry::InstalledStateRegistry::load().installed_models;
    let mut schema = ctx.state.permission_schema.write().await;
    let mut changed = false;
    for (name, slot) in &mut schema.active_slots {
        let cloud_kind = cluaiz_core::providers::MEDIA_SLOTS.iter().find(|(key, _, _)| name.as_str() == *key).map(|(_, kind, _)| *kind);
        if slot.model_id.as_ref().is_some_and(|id| {
            !installed.contains_key(id) && !cloud_kind.is_some_and(|kind| {
                providers.map_or_else(|| id.contains('/'), |providers| providers.media_default(id, kind).is_some())
            })
        }) {
            *slot = cluaiz_security::SlotConfig::default();
            changed = true;
        }
    }
    if changed {
        let _ = schema.save();
    }
    schema.clone()
}

fn set_gguf(patch: Value) -> Result<(), CepError> {
    let parsed: GgufPatch = serde_json::from_value(patch).map_err(|e| bad_patch(Section::Gguf, e))?;
    let mut current = Settings::current();
    let opt = &mut current.optimization;
    if let Some(n) = parsed.n_gpu_layers {
        // -1 = Auto (planner decides), 0 = CPU only, N = exactly N layers
        opt.n_gpu_layers = if n < 0 { None } else { Some(n) };
    }
    if let Some(n_ctx) = parsed.n_ctx {
        opt.set_context_setting(cluaiz_core::ContextSetting::from_llama_n_ctx(n_ctx));
    }
    if let Some(no_mmap) = parsed.no_mmap {
        opt.use_mmap = Some(!no_mmap);
    }
    if let Some(b) = parsed.batch_size {
        opt.batch_size = Some(b);
    }
    if let Some(ub) = parsed.ubatch_size {
        opt.ubatch_size = Some(ub);
    }
    if let Some(think_mode) = parsed.think_mode {
        opt.think_mode = think_mode;
    }
    if let Some(sp) = parsed.samplers {
        current.samplers = cluaiz_core::SamplerDefaults {
            temp: sp.temp,
            top_p: sp.top_p,
            top_k: sp.top_k,
            min_p: sp.min_p,
            presence_penalty: sp.presence_penalty,
            frequency_penalty: sp.frequency_penalty,
            repeat_penalty: sp.repeat_penalty,
            seed: sp.seed,
        };
    }
    Settings::update(current).map_err(save_error)
}

/// The first write of the context section backs up `settings.json` next to it
fn set_context(patch: Value) -> Result<(), CepError> {
    let Some(fields) = patch.as_object() else {
        return Err(bad_patch(Section::Context, "the patch must be an object"));
    };
    let mut settings = Settings::current();
    let mut value = serde_json::to_value(&settings.context).unwrap_or_default();
    for (key, field) in fields {
        if value.get(key).is_none() {
            return Err(bad_patch(Section::Context, format!("unknown field '{key}'")));
        }
        value[key] = field.clone();
    }
    let policy: cluaiz_context::Policy = serde_json::from_value(value)
        .ok()
        .filter(context_plan::valid)
        .ok_or_else(|| bad_patch(Section::Context, "percentages must be whole numbers from 0 to 100 and recent_turns_min at most 50"))?;
    let path = cluaiz_core::EnvironmentManager::current().config_dir().join("settings.json");
    let has_section = std::fs::read_to_string(&path).is_ok_and(|text| text.contains("\"context\""));
    if path.exists() && !has_section {
        let backup = path.with_file_name(format!("settings.json.bak-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::copy(&path, &backup).map_err(|e| save_error(format!("could not back up settings.json: {e}")))?;
        tracing::info!("🗂️ [Context] Backed up settings.json to {:?}", backup);
    }
    settings.context = policy;
    Settings::update(settings).map_err(save_error)
}

/// The limits apply at once
fn set_kv(patch: Value) -> Result<(), CepError> {
    let patch: KvPatch = serde_json::from_value(patch).map_err(|e| bad_patch(Section::Kv, e))?;
    let mut settings = Settings::current();
    if let Some(enabled) = patch.enabled {
        settings.kv.enabled = enabled;
    }
    if let Some(gb) = patch.max_disk_gb {
        if !gb.is_finite() || gb < 0.0 {
            return Err(bad_patch(Section::Kv, "max_disk_gb must be 0 or more"));
        }
        settings.kv.max_disk_gb = gb;
    }
    if let Some(days) = patch.max_age_days {
        settings.kv.max_age_days = days;
    }
    let limits = settings.kv.clone();
    Settings::update(settings).map_err(save_error)?;
    cluaiz_runtime::session_kv::enforce_limits(&limits, None);
    Ok(())
}

async fn set(ctx: &CallCtx, section: Section, patch: Value) -> Result<(), CepError> {
    match section {
        Section::Gguf => tokio::task::spawn_blocking(move || set_gguf(patch)).await.map_err(|_| CepError::internal("config.set"))?,
        Section::Onnx => {
            let mut current = Settings::current();
            current.onnx = current.onnx.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Optimization => {
            // Merged over the saved settings: replacing the whole struct would reset every other field
            let mut current = Settings::current();
            current.optimization = current.optimization.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Context => set_context(patch),
        Section::Storage => {
            let patch: StoragePatch = serde_json::from_value(patch).map_err(|e| bad_patch(section, e))?;
            let mut current = Settings::current();
            current.storage_cleanup_policy = patch.cleanup_policy;
            Settings::update(current).map_err(save_error)
        }
        Section::Delete => {
            let mut current = Settings::current();
            current.delete = current.delete.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Kv => set_kv(patch),
        Section::AgentFiles => {
            // A file with a mistake is not written over: the caller gets what is wrong in it
            let current = cluaiz_core::AgentFiles::load().map_err(|e| bad_patch(section, e))?;
            current.merged_with(&patch).map_err(|e| bad_patch(section, e))?.save().map_err(save_error)
        }
        Section::Ops => {
            let mut current = Settings::current();
            current.ops = current.ops.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Artifacts => {
            let mut current = Settings::current();
            current.artifacts = current.artifacts.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Auth => {
            let mut current = Settings::current();
            current.auth = current.auth.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Serving => {
            let mut current = Settings::current();
            current.serving = current.serving.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Voice => {
            let mut current = Settings::current();
            current.voice = current.voice.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Embeddings => {
            // Merged over the saved settings, nested objects too; the queue reads them on its next round
            let mut current = Settings::current();
            current.embeddings = current.embeddings.merged_with(&patch).map_err(|e| bad_patch(section, e))?;
            Settings::update(current).map_err(save_error)
        }
        Section::Engine => {
            let mut patch = patch;
            let slot_updates = patch.as_object_mut().and_then(|patch| patch.remove("active_slot_updates"))
                .map(serde_json::from_value::<std::collections::HashMap<String, cluaiz_security::SlotConfig>>)
                .transpose().map_err(|error| bad_patch(section, error))?;
            let mut current = ctx.state.permission_schema.write().await;
            let mut schema = current.clone();
            schema.merge_patch(&patch).map_err(|message| bad_patch(section, message))?;
            if let Some(updates) = slot_updates {
                schema.active_slots.extend(updates);
            }
            schema.save().map_err(save_error)?;
            *current = schema;
            Ok(())
        }
    }
}

/// Who may call the Engine, and what runs without asking, is the owner's choice, as in `tokens.*`: a key
/// with the write scope could otherwise give itself more than the owner gave it
fn owners_choice(section: Section, patch: &Value) -> bool {
    const FIELDS: [&str; 4] = ["api_auth", "agent_security_mode", "os_sandbox", "exec"];
    match section {
        Section::Auth => true,
        Section::Engine => FIELDS.iter().any(|field| patch.get(field).is_some()),
        // The backups hold the keys: moving their folder would open the old ones
        Section::Ops => patch.get("backup_dir").is_some(),
        _ => false,
    }
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "config.get",
            Meta::new(Scope::Read, "The saved settings: one section, or all of them").no_mcp().example(
                json!({ "section": "kv" }),
                json!({ "kv": { "enabled": true, "max_disk_gb": 10.0, "max_age_days": 30 } }),
            ),
            |ctx: CallCtx, _: Call, p: Get| async move {
                let sections: Vec<Section> = p.section.map(|s| vec![s]).unwrap_or_else(|| SECTIONS.to_vec());
                let mut out = serde_json::Map::new();
                for section in sections {
                    out.insert(section.name().to_string(), section_value(&ctx, section).await);
                }
                Ok(Value::Object(out))
            },
        )
        .add(
            "config.set",
            Meta::new(Scope::Write, "Changes the given fields of one settings section; answers with the section as saved")
                .no_mcp()
                .error(-32602, "invalid_params", "An unknown field or an invalid value in `patch` (section engine ignores unknown fields instead)")
                .error(-32002, "forbidden", "Section auth, or `api_auth`, `agent_security_mode`, `os_sandbox` or `exec` of section engine, was sent by someone other than the owner")
                .error(-32010, "settings_not_saved", "settings.json or permission.json could not be written")
                .example(
                json!({ "section": "context", "patch": { "cross_chat": "ask" } }),
                json!({ "context": { "cross_chat": "ask" } }),
            ),
            |ctx: CallCtx, call: Call, p: Set| async move {
                if owners_choice(p.section, &p.patch) && !call.principal.owner {
                    return Err(CepError::forbidden("owner"));
                }
                let storage_before = Settings::current().auth.key_storage;
                set(&ctx, p.section, p.patch).await?;
                let mut out = serde_json::Map::new();
                if p.section == Section::Auth {
                    let storage_after = Settings::current().auth.key_storage;
                    if let Some(note) = super::tokens::key_storage_switched(&ctx, storage_before, storage_after).await? {
                        out.insert("note".to_string(), json!(note));
                    }
                }
                out.insert(p.section.name().to_string(), section_value(&ctx, p.section).await);
                Ok(Value::Object(out))
            },
        );
}
