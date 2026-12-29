//! ═══════════════════════════════════════════════════════════════════════
//!   Registry: Live Installed State & Slot Manager (.cluaiz/config/model_registry.json)
//! ═══════════════════════════════════════════════════════════════════════

use crate::models::types::entities::{SlotType, SlotTypeTasksExt};
use crate::models::types::manifest::{ModelRegistry, ModelRegistryEntry, RegistryModelFile};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use tracing::info;

/// The registry as last parsed, with the file it came from and a hash of its bytes: a lookup
/// reads the JSON (cheap) and parses it again only when it changed. The JSON is the only copy
/// on disk.
static PARSED: LazyLock<Mutex<Option<(PathBuf, u64, ModelRegistry)>>> = LazyLock::new(|| Mutex::new(None));

/// Held from the read to the write of every change, so two changes at once never write over each
/// other's result (run 115: 4 users and a model switch at once).
static UPDATE: Mutex<()> = Mutex::new(());

/// Numbers the temporary files of this process, so two writers never share one
static TEMPORARY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Moves a file that could not be read to `<name>.broken-<unix seconds>` beside it
fn set_aside_broken(path: &Path) -> Option<PathBuf> {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let name = path.file_name()?.to_string_lossy().into_owned();
    let kept = path.with_file_name(format!("{name}.broken-{seconds}"));
    std::fs::rename(path, &kept).ok().map(|_| kept)
}

fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

pub struct InstalledStateRegistry;

/// Folders that are no complete model, as they were when that was found: they are looked at again only
/// after something in them changed, not with every read of the registry
fn refused() -> std::sync::MutexGuard<'static, HashSet<(PathBuf, Option<std::time::SystemTime>)>> {
    static REFUSED: LazyLock<Mutex<HashSet<(PathBuf, Option<std::time::SystemTime>)>>> = LazyLock::new(Default::default);
    REFUSED.lock().unwrap_or_else(|e| e.into_inner())
}

fn dir_state(dir: &Path) -> (PathBuf, Option<std::time::SystemTime>) {
    // With its own folders: the files of an ONNX model lie in `onnx/`
    let inner = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let changed = |path: PathBuf| std::fs::metadata(path).and_then(|data| data.modified()).ok();
    (dir.to_path_buf(), inner.chain([dir.to_path_buf()]).filter_map(changed).max())
}

impl InstalledStateRegistry {
    /// Resolves the absolute path to model_registry.json dynamically via EnvironmentManager
    pub fn get_registry_path() -> PathBuf {
        cluaiz_core::EnvironmentManager::current().model_registry_json_path()
    }

    /// Loads the registry from `model_registry.json` (parsed again only when it changed).
    /// Reads without `UPDATE` (a write is a rename, so a reader never sees half a file); takes it
    /// only when a model is gone or capabilities changed and the file must be written.
    pub fn load() -> ModelRegistry {
        let mut reg = Self::read_snapshot();
        let removed = Self::drop_missing(&mut reg);
        let refreshed = Self::refresh_capabilities(&mut reg);
        let root = crate::models::registry::ModelVault::root_dir();
        if !removed && !refreshed && !Self::has_unregistered_folder(&reg, &root) {
            return reg;
        }
        Self::update(|r| Self::add_new_folders(r, &root)).0
    }

    /// Reads the registry, drops models whose files are gone, refreshes capabilities, applies
    /// `change` (true when it changed something) and writes the result when anything changed, all
    /// under `UPDATE`
    fn update(change: impl FnOnce(&mut ModelRegistry) -> bool) -> (ModelRegistry, Result<(), String>) {
        let _held = UPDATE.lock().unwrap_or_else(|e| e.into_inner());
        let mut reg = Self::read_snapshot();
        let removed = Self::drop_missing(&mut reg);
        let refreshed = Self::refresh_capabilities(&mut reg);
        let changed = change(&mut reg);
        let written = if removed || refreshed || changed { Self::write(&reg) } else { Ok(()) };
        (reg, written)
    }

    /// Registry id of an installed weight file, else its file name
    pub fn id_for_path(path: &Path) -> String {
        let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let target = canonical(path);
        Self::load()
            .installed_models
            .values()
            .find(|e| e.primary_path().map(|p| canonical(&p) == target).unwrap_or(false))
            .map(|e| e.id.clone())
            .unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
    }

    /// Resolve one installed model without refreshing/writing every other package.
    /// The caller inspects the selected package; the authoritative registry is reread each call.
    pub fn find(model_id: &str) -> Option<ModelRegistryEntry> {
        let reg = Self::read_snapshot();
        if let Some(found) = Self::find_in(&reg, model_id) {
            return Some(found.clone());
        }
        let root = crate::models::registry::ModelVault::root_dir();
        if !Self::has_unregistered_folder(&reg, &root) {
            return None;
        }
        let updated = Self::update(|r| Self::add_new_folders(r, &root)).0;
        Self::find_in(&updated, model_id).cloned()
    }

    fn find_in<'a>(reg: &'a ModelRegistry, model_id: &str) -> Option<&'a ModelRegistryEntry> {
        let clean = model_id.trim_end_matches(".gguf");
        reg.installed_models
            .get(model_id)
            .or_else(|| reg.installed_models.get(clean))
            .or_else(|| {
                reg.installed_models.values().find(|entry| {
                    entry.id.eq_ignore_ascii_case(model_id) || entry.id.eq_ignore_ascii_case(clean)
                })
            })
            .filter(|entry| entry.primary_path().is_some_and(|path| path.is_file()))
    }

    fn read_snapshot() -> ModelRegistry {
        Self::read_snapshot_at(&Self::get_registry_path())
    }

    fn read_snapshot_at(path: &Path) -> ModelRegistry {
        let Ok(bytes) = std::fs::read(path) else {
            return ModelRegistry::default();
        };
        let hash = content_hash(&bytes);
        {
            let parsed = PARSED.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((cached_path, cached_hash, reg)) = parsed.as_ref() {
                if cached_path == path && *cached_hash == hash {
                    return reg.clone();
                }
            }
        }
        let reg = match serde_json::from_slice::<ModelRegistry>(&bytes) {
            Ok(reg) => reg,
            // A file that cannot be read is kept aside, so the next save (a scan of the model
            // folders) does not write over it; the models are registered again from their folders
            Err(error) => {
                let kept = set_aside_broken(path);
                tracing::warn!(
                    "⚠️ [Registry] {} could not be read ({error}); kept as {} and the models are registered again from their folders",
                    path.display(),
                    kept.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "nothing (it could not be moved)".into())
                );
                return ModelRegistry::default();
            }
        };
        *PARSED.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.to_path_buf(), hash, reg.clone()));
        reg
    }

    /// Removes entries whose folder or primary weight file is gone (deleted outside Cluaiz).
    /// Returns true when something was removed.
    fn drop_missing(reg: &mut ModelRegistry) -> bool {
        let before = reg.installed_models.len();
        reg.installed_models.retain(|_, entry| {
            let dir = Path::new(&entry.local_dir);
            dir.exists()
                && entry
                    .files
                    .iter()
                    .find(|f| f.is_primary)
                    .map(|p| dir.join(&p.name).exists())
                    .unwrap_or(true)
        });
        reg.installed_models.len() != before
    }

    /// Persists the active ModelRegistry to `model_registry.json`
    pub fn save(reg: &ModelRegistry) -> Result<(), String> {
        let _held = UPDATE.lock().unwrap_or_else(|e| e.into_inner());
        Self::write(reg)
    }

    fn write(reg: &ModelRegistry) -> Result<(), String> {
        Self::write_at(&Self::get_registry_path(), reg)
    }

    fn write_at(path: &Path, reg: &ModelRegistry) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let content =
            serde_json::to_string_pretty(reg).map_err(|e| format!("Serialization error: {}", e))?;

        // A temporary file of its own beside it, then a rename: a reader sees the old or the new file,
        // never half of one. Before 2026-12-07 every writer used `model_registry.json.tmp`: a second
        // writer emptied it while the first renamed it, and readers found an empty registry (run 115).
        let number = TEMPORARY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temporary = path.with_extension(format!("json.{}-{number}.tmp", std::process::id()));
        if let Err(error) = std::fs::write(&temporary, &content).and_then(|_| std::fs::rename(&temporary, path)) {
            let _ = std::fs::remove_file(&temporary);
            return Err(format!("Write error: {error}"));
        }
        *PARSED.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((path.to_path_buf(), content_hash(content.as_bytes()), reg.clone()));
        Ok(())
    }

    fn refresh_capabilities(reg: &mut ModelRegistry) -> bool {
        let mut changed = false;
        for entry in reg
            .installed_models
            .values_mut()
            .filter(|entry| entry.format_type == "gguf" || entry.format_type == "onnx")
        {
            let Some(primary) = entry.primary_path() else {
                continue;
            };
            let dir = Path::new(&entry.local_dir);
            let snapshot = crate::capabilities::PackageCapabilities::asset_snapshot(dir);
            let canonical = primary.canonicalize().ok();
            let contract = if entry.format_type == "onnx" {
                cluaiz_core::model_assets::PackageAssets::from_directory(dir).ok().flatten()
            } else { None };
            if entry.metadata.capabilities.as_ref().is_some_and(|package| {
                package.asset_snapshot == snapshot
                    && canonical.as_ref() == Some(&package.primary_file)
                    && package.asset_contract == contract
            }) {
                continue;
            }
            let package = crate::capabilities::PackageCapabilities::inspect(&primary).ok();
            let tasks = match entry.format_type.as_str() {
                "onnx" => package.as_ref().map(|p| p.onnx_tasks()),
                _ => package.as_ref().map(|p| p.gguf_tasks()),
            };
            for task in tasks.unwrap_or_default() {
                if !entry.supported_tasks.contains(&task) {
                    entry.supported_tasks.push(task);
                }
            }
            if entry.category == "chat" {
                let inputs = package
                    .as_ref()
                    .map(|package| package.supported_inputs())
                    .unwrap_or_default();
                entry
                    .supported_tasks
                    .retain(|task| task != "multimodal-vision" && task != "multimodal-audio");
                for (input, task) in [
                    (cluaiz_core::Modality::Image, "multimodal-vision"),
                    (cluaiz_core::Modality::Audio, "multimodal-audio"),
                ] {
                    if inputs.contains(&input) {
                        entry.supported_tasks.push(task.to_owned());
                    }
                }
            }
            entry.metadata.capabilities = package;
            changed = true;
        }
        changed
    }

    /// Registers a newly installed model entry into model_registry.json
    pub fn register_model(entry: ModelRegistryEntry) -> Result<(), String> {
        Self::update(|reg| {
            reg.installed_models.insert(entry.id.clone(), entry);
            true
        })
        .1
    }

    /// Removes an uninstalled model from model_registry.json
    pub fn unregister_model(model_id: &str) -> Result<(), String> {
        Self::update(|reg| reg.installed_models.remove(model_id).is_some()).1
    }

    /// Retrieves all installed models for a specific SlotType
    pub fn get_models_for_slot(slot: &SlotType) -> Vec<ModelRegistryEntry> {
        let reg = Self::load();
        let target_category = slot.as_str();
        reg.installed_models
            .into_values()
            .filter(|m| m.category == target_category)
            .collect()
    }

    /// Registry entry for one model folder. The primary weight file is `primary` when given, else the
    /// `huggingface_filename` of the folder's model_manifest.json (written at download), else the first
    /// .gguf / .onnx file by name. None when the folder holds no weight file.
    pub fn entry_for_folder(
        category: &str,
        dir: &Path,
        primary: Option<&str>,
        huggingface_repo: &str,
    ) -> Option<ModelRegistryEntry> {
        let id = dir.file_name()?.to_string_lossy().to_string();
        let mut weight_files = Vec::new();
        let mut extra_files_list = Vec::new();
        for f in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
            let fname = f.file_name().to_string_lossy().to_string();
            if fname.starts_with('.') || fname == "cluaiz-engine.ready" {
                continue;
            }
            let fpath = f.path();
            if fpath.is_dir() {
                let subfolder_files: Vec<serde_json::Value> = std::fs::read_dir(&fpath)
                    .map(|deep| {
                        deep.filter_map(|e| e.ok())
                            .map(|df| {
                                serde_json::Value::String(
                                    df.file_name().to_string_lossy().to_string(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut sub_map = serde_json::Map::new();
                sub_map.insert(fname, serde_json::Value::Array(subfolder_files));
                extra_files_list.push(serde_json::Value::Object(sub_map));
            } else if fname.ends_with(".gguf") || fname.ends_with(".onnx") {
                let size = f.metadata().map(|m| m.len()).unwrap_or(0);
                weight_files.push((fpath, fname, size));
            } else {
                extra_files_list.push(serde_json::Value::String(fname));
            }
        }
        weight_files.sort_by(|a, b| a.1.cmp(&b.1));

        let from_manifest = || -> Option<String> {
            let text = std::fs::read_to_string(dir.join("model_manifest.json")).ok()?;
            let value: serde_json::Value = serde_json::from_str(&text).ok()?;
            let name = value.get("huggingface_filename")?.as_str()?;
            Path::new(name)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
        };
        let wanted = primary.map(str::to_string).or_else(from_manifest);
        let (p_path, p_name, _) = wanted
            .and_then(|w| weight_files.iter().find(|(_, n, _)| *n == w))
            .or_else(|| {
                weight_files
                    .iter()
                    .find(|(_, name, _)| !crate::fetcher::AssetBundler::is_helper_gguf(name))
            })?
            .clone();

        let format_type = if p_name.ends_with(".gguf") {
            "gguf"
        } else {
            "onnx"
        };
        let (slot_type, caps, metadata, requires_gpu) =
            crate::models::prober::ModelProber::discover(&p_path, dir, category);
        let files = weight_files
            .iter()
            .map(|(_, name, size)| RegistryModelFile {
                name: name.clone(),
                size_bytes: *size,
                is_primary: *name == p_name,
            })
            .collect();

        let mut supported_tasks = slot_type.supported_tasks(&caps);
        let package_tasks = metadata.capabilities.as_ref().map(|p| {
            if format_type == "onnx" {
                p.onnx_tasks()
            } else {
                p.gguf_tasks()
            }
        });
        for task in package_tasks.unwrap_or_default() {
            if !supported_tasks.contains(&task) {
                supported_tasks.push(task);
            }
        }
        Some(ModelRegistryEntry {
            id,
            category: slot_type.as_str().to_string(),
            format_type: format_type.to_string(),
            huggingface_repo: huggingface_repo.to_string(),
            local_dir: dir.to_string_lossy().to_string(),
            files,
            extra_files: serde_json::Value::Array(extra_files_list),
            supported_tasks,
            requires_gpu,
            metadata,
        })
    }

    /// Registers every model folder in the category folders that is not in the registry yet (models
    /// copied in by hand, or downloaded while registration was missing). Registered models are left as
    /// they are, so a server start only probes new folders.
    pub fn sync_from_disk(models_root: &Path) -> ModelRegistry {
        Self::update(|reg| Self::add_new_folders(reg, models_root)).0
    }

    pub(crate) fn has_unregistered_folder(reg: &ModelRegistry, models_root: &Path) -> bool {
        for (category, _) in crate::models::registry::ModelVault::category_dirs() {
            let Ok(entries) = std::fs::read_dir(models_root.join(category)) else { continue };
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() || std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
                    continue;
                }
                let id = entry.file_name().to_string_lossy().to_string();
                if reg.installed_models.contains_key(&id) || dir.join(crate::fetcher::ModelDownloader::DOWNLOAD_META_FILE).exists() {
                    continue;
                }
                if refused().contains(&dir_state(&dir)) {
                    continue;
                }
                let has_weight = std::fs::read_dir(&dir).ok().is_some_and(|files| {
                    files.flatten().any(|f| {
                        let name = f.file_name().to_string_lossy().to_ascii_lowercase();
                        name.ends_with(".gguf") || name.ends_with(".onnx")
                    })
                });
                if has_weight { return true; }
            }
        }
        false
    }

    fn add_new_folders(reg: &mut ModelRegistry, models_root: &Path) -> bool {
        let mut added = Vec::new();
        for (category, _) in crate::models::registry::ModelVault::category_dirs() {
            let Ok(entries) = std::fs::read_dir(models_root.join(category)) else {
                continue;
            };
            for entry in entries.filter_map(|e| e.ok()) {
                let dir = entry.path();
                let id = entry.file_name().to_string_lossy().to_string();
                if !dir.is_dir() || reg.installed_models.contains_key(&id) || dir.join(crate::fetcher::ModelDownloader::DOWNLOAD_META_FILE).exists() {
                    continue;
                }
                let state = dir_state(&dir);
                let Some(registry_entry) = Self::entry_for_folder(category, &dir, None, "") else {
                    refused().insert(state);
                    continue;
                };
                {
                    // A pull that stopped before its helper files is not a model that can load
                    let incomplete = registry_entry.metadata.capabilities.as_ref().is_some_and(|package| {
                        !package.onnx_graphs.is_empty() && !package.missing_onnx_assets().is_empty()
                    });
                    if incomplete {
                        refused().insert(state);
                        continue;
                    }
                    added.push(id.clone());
                    reg.installed_models.insert(id, registry_entry);
                }
            }
        }
        if !added.is_empty() {
            info!(
                "📦 [Registry] Registered model folders found on disk: {}",
                added.join(", ")
            );
        }
        !added.is_empty()
    }
}

#[cfg(test)]
#[path = "installed_state_tests.rs"]
mod tests;
