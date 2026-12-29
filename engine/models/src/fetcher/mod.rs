pub mod asset_bundler;
pub mod auto_heal;
pub mod client;
pub mod downloader;
pub mod hf_access;
pub mod hf_hub;
pub mod package_bundler;
pub mod resolve;

pub use asset_bundler::AssetBundler;
pub use auto_heal::AutoHeal;
pub use client::{parse_hf_repository, resolve_model_repo, resolve_model_repo_with_fallback, RegistryClient, RegistryResolveError};
pub use downloader::{DownloadEvent, FileDownloader};
pub use hf_hub::{HfTreeItem, HfVariant, HuggingFaceHub};
pub use resolve::{default_variant, discard, pull, resolve, DownloadPlan, FirstVariant, Pulled, ResolveStep, ResolveUi, Resolved};

use crate::models::types::manifest::{ModelAsset, ModelManifest};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::sync::mpsc;

pub struct ModelDownloader;

impl ModelDownloader {
    /// Read-only readiness check shared by install and CLI cache/repair decisions.
    pub fn validate_package(primary: &Path) -> Result<(), String> {
        if !primary.is_file() {
            return Err("Primary model file is missing".into());
        }
        if primary
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        {
            let package = crate::capabilities::PackageCapabilities::inspect(primary)
                .map_err(|e| e.to_string())?;
            let missing = package.missing_onnx_assets();
            if !missing.is_empty() {
                return Err(format!(
                    "Required ONNX package assets are missing: {}",
                    missing.join(", ")
                ));
            }
        }
        Ok(())
    }
    pub fn get_models_dir() -> PathBuf {
        cluaiz_core::EnvironmentManager::current()
            .ensure_models_dir()
            .unwrap_or_else(|_| cluaiz_core::EnvironmentManager::current().models_dir())
    }

    pub fn is_model_cached(category: &str, repo_id: &str, filename: &str) -> bool {
        Self::get_cached_path(category, repo_id, filename).is_some()
    }

    /// Vault folder of a model: `<models>/<category>/<last part of the id, ':' written as '-'>`.
    /// Every download, lookup and delete uses this one rule.
    pub fn model_dir(category: &str, model_id: &str) -> PathBuf {
        let name = model_id
            .split('/')
            .next_back()
            .unwrap_or(model_id)
            .replace(':', "-");
        crate::models::registry::ModelVault::resolve_category_dir(category).join(name)
    }

    pub fn get_cached_path(category: &str, repo_id: &str, filename: &str) -> Option<PathBuf> {
        let repo_path = Self::model_dir(category, repo_id);

        let file_basename = Path::new(filename)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(filename);

        let weight_path = repo_path.join(file_basename);
        if weight_path.exists() {
            return Some(weight_path);
        }

        if let Ok(entries) = std::fs::read_dir(&repo_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("gguf")
                    || path.extension().and_then(|s| s.to_str()) == Some("onnx")
                {
                    return Some(path);
                }
            }
        }
        None
    }

    /// Synchronous block_on download wrapper
    pub fn download_gguf(
        category: &str,
        repo_id: &str,
        download_url: &str,
        filename: &str,
        assets: Vec<ModelAsset>,
        manifest: Option<ModelManifest>,
        tx: mpsc::Sender<DownloadEvent>,
        abort: Arc<AtomicBool>,
    ) -> Result<PathBuf, String> {
        let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
        rt.block_on(async {
            Self::download_gguf_async(
                category,
                repo_id,
                download_url,
                filename,
                assets,
                manifest,
                tx,
                abort,
            )
            .await
        })
    }

    /// Async download with progress channel, abort token, and manifest persistence
    pub async fn download_gguf_async(
        category: &str,
        repo_id: &str,
        download_url: &str,
        filename: &str,
        _assets: Vec<ModelAsset>,
        manifest: Option<ModelManifest>,
        tx: mpsc::Sender<DownloadEvent>,
        abort: Arc<AtomicBool>,
    ) -> Result<PathBuf, String> {
        let dest_dir = Self::model_dir(category, repo_id);
        std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

        let file_basename = Path::new(filename)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(filename);

        let client = reqwest::Client::builder()
            // No total timeout: a large file on a slow link takes longer than any fixed limit.
            // A connection that stops sending fails after a minute and the download continues.
            .connect_timeout(std::time::Duration::from_secs(30))
            .read_timeout(std::time::Duration::from_secs(60))
            .user_agent("cluaiz/1.0")
            .build()
            .map_err(|e| e.to_string())?;

        let dest_file = dest_dir.join(file_basename);
        FileDownloader::download_single_file(&client, download_url, &dest_file, tx, abort).await?;

        // Save manifest if present
        if let Some(m) = manifest {
            if let Ok(json_str) = serde_json::to_string_pretty(&m) {
                let _ = std::fs::write(dest_dir.join("model_manifest.json"), json_str);
            }
        }

        Ok(dest_file)
    }

    /// Purges a model directory with 3 retry attempts
    pub fn purge_model(category: &str, repo_id: &str) -> Result<(), String> {
        let path = Self::model_dir(category, repo_id);
        if !path.exists() {
            return Err("Model directory not found".to_string());
        }
        Self::remove_folder(&path)?;
        let id = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        crate::models::registry::InstalledStateRegistry::unregister_model(&id)
    }

    /// Deletes a model folder (3 tries: Windows keeps a file locked for a moment after it is closed)
    fn remove_folder(path: &Path) -> Result<(), String> {
        cluaiz_core::remove_permanent(path).map_err(|e| format!("{e} (is the model loaded by a running server?)"))
    }

    /// Deletes an installed model by its registry id (`cluaiz list`): its folder as `mode` says (none: the
    /// setting `delete.mode`) and its entry.
    /// Unregisters only after the folder is gone, so a failed or `no_bin` delete leaves the model installed.
    pub fn uninstall(
        model_id: &str,
        mode: Option<cluaiz_core::DeleteMode>,
    ) -> Result<(PathBuf, cluaiz_core::DeleteMode), cluaiz_core::DeleteError> {
        let reg = crate::models::registry::InstalledStateRegistry::load();
        let entry = reg.installed_models.get(model_id).ok_or_else(|| {
            cluaiz_core::DeleteError::Failed(format!("model '{}' is not installed (see `cluaiz list`)", model_id))
        })?;
        let dir = PathBuf::from(&entry.local_dir);
        let went = if dir.exists() { cluaiz_core::delete_path(&dir, mode)? } else { cluaiz_core::DeleteMode::Permanent };
        crate::models::registry::InstalledStateRegistry::unregister_model(model_id)
            .map_err(cluaiz_core::DeleteError::Failed)?;
        Ok((dir, went))
    }

    /// File holding the original download id (`owner/name:QUANT`) while a pull is unfinished.
    pub const DOWNLOAD_META_FILE: &str = ".download.json";

    pub fn write_download_meta(dir: &Path, id: &str, name: &str) {
        let data = serde_json::json!({ "id": id, "name": name });
        let _ = std::fs::write(dir.join(Self::DOWNLOAD_META_FILE), data.to_string());
    }

    pub fn read_download_meta(dir: &Path) -> Option<(String, String)> {
        let raw = std::fs::read_to_string(dir.join(Self::DOWNLOAD_META_FILE)).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let id = val.get("id")?.as_str()?.trim();
        if id.is_empty() { return None; }
        let name = val.get("name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).unwrap_or(id);
        Some((id.to_string(), name.to_string()))
    }

    /// Whether a download of this process writes into the folder of `key` (as `discard_local` takes it)
    pub fn is_downloading(key: &str) -> bool {
        Self::local_download(key).is_some_and(|dir| Writing::is(&dir))
    }

    fn refuse_if_installed(dir: &Path) -> Result<(), String> {
        if Writing::is(dir) {
            return Err(format!("{} is still being downloaded; stop the download first", dir.display()));
        }
        let registry = crate::models::registry::InstalledStateRegistry::load();
        let folder = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        if registry.installed_models.values().any(|entry| {
            let local = Path::new(&entry.local_dir);
            local.canonicalize().map(|path| path == folder).unwrap_or(local == dir)
        }) {
            return Err(format!("{} holds an installed model; remove it instead", dir.display()));
        }
        Ok(())
    }

    /// The download folder named `<category>/<folder>` or matching the `.download.json` id `key`.
    fn local_download(key: &str) -> Option<PathBuf> {
        let root = crate::models::registry::ModelVault::root_dir();
        let mut target = None;
        let parts: Vec<&str> = key.split('/').collect();
        if parts.len() == 2 && crate::models::registry::ModelVault::category_dirs().iter().any(|(c, _)| *c == parts[0])
            && !parts[1].is_empty() && !parts[1].contains(['\\', '\0']) && parts[1] != "." && parts[1] != ".."
        {
            let dir = root.join(parts[0]).join(parts[1]);
            if dir.exists() { target = Some(dir); }
        }
        if target.is_none() {
            for (category, _) in crate::models::registry::ModelVault::category_dirs() {
                let Ok(entries) = std::fs::read_dir(root.join(category)) else { continue };
                for entry in entries.flatten() {
                    let dir = entry.path();
                    if dir.is_dir() && Self::read_download_meta(&dir).is_some_and(|(id, _)| id.eq_ignore_ascii_case(key)) {
                        target = Some(dir);
                        break;
                    }
                }
                if target.is_some() { break; }
            }
        }
        target
    }

    /// Removes the unfinished download folder that `local_download` finds.
    pub fn discard_local(key: &str) -> Result<Option<PathBuf>, String> {
        let Some(dir) = Self::local_download(key) else { return Ok(None) };
        if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("{} is a symbolic link", dir.display()));
        }
        Self::refuse_if_installed(&dir)?;
        Self::remove_folder(&dir)?;
        Ok(Some(dir))
    }

    /// The manifest and files a download of `files` fetches: an ONNX model's helper files come with it
    async fn bundle(manifest: &ModelManifest, files: &[String]) -> Result<(ModelManifest, Vec<String>), String> {
        if files.len() == 1 && files[0].ends_with(".onnx") && !manifest.huggingface_repo.is_empty() {
            HuggingFaceHub::bundle_for_manifest(manifest).await
        } else {
            Ok((manifest.clone(), files.to_vec()))
        }
    }

    /// Removes what a download that did not finish left (its `.part` and finished files): the vault
    /// folder `install` would use for `files`, when no installed model is registered in it. Returns
    /// the folder removed, or `None` when there was nothing to remove.
    pub async fn discard(manifest: &ModelManifest, files: &[String]) -> Result<Option<PathBuf>, String> {
        let (manifest, _) = Self::bundle(manifest, files).await?;
        let dir = Self::model_dir(&manifest.category, &manifest.id);
        if !dir.exists() {
            return Ok(None);
        }
        Self::refuse_if_installed(&dir)?;
        let folder = dir.clone();
        tokio::task::spawn_blocking(move || Self::remove_folder(&folder))
            .await
            .map_err(|error| error.to_string())??;
        Ok(Some(dir))
    }

    /// Downloads `files` of a model into its vault folder and registers it in model_registry.json, as the
    /// old ModelManager did: files already on disk are kept, a failed or stopped download keeps what arrived
    /// (the next run continues from it), and nothing is registered unless the primary weight file is there.
    /// Relocates graph-parent files together and preserves shared helper folders.
    /// Returns the primary weight file.
    pub async fn install(
        manifest: &ModelManifest,
        files: &[String],
        tx: mpsc::Sender<DownloadEvent>,
        abort: Arc<AtomicBool>,
    ) -> Result<PathBuf, String> {
        Self::install_with_source(manifest, files, None, tx, abort).await
    }

    pub async fn install_with_source(
        manifest: &ModelManifest,
        files: &[String],
        source_id: Option<&str>,
        tx: mpsc::Sender<DownloadEvent>,
        abort: Arc<AtomicBool>,
    ) -> Result<PathBuf, String> {
        let (manifest, files) = Self::bundle(manifest, files).await?;
        let (manifest, files) = (&manifest, files.as_slice());
        let dir = Self::model_dir(&manifest.category, &manifest.id);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("could not create {}: {}", dir.display(), e))?;
        let _writing = Writing::start(&dir);
        let meta_id = source_id.unwrap_or(&manifest.id);
        Self::write_download_meta(&dir, meta_id, if manifest.name.is_empty() { meta_id } else { &manifest.name });
        let primary_name = Path::new(&manifest.huggingface_filename)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| manifest.huggingface_filename.clone());

        let client = reqwest::Client::builder()
            // No total timeout: a large file on a slow link takes longer than any fixed limit.
            // A connection that stops sending fails after a minute and the download continues.
            .connect_timeout(std::time::Duration::from_secs(30))
            .read_timeout(std::time::Duration::from_secs(60))
            .user_agent("cluaiz/1.0")
            .build()
            .map_err(|e| e.to_string())?;

        // `huggingface_filename` is the primary's flat name; its repository path (e.g.
        // `onnx/encoder_model.onnx`) decides which folder is placed at the top of the vault folder
        let primary_repo_path = files
            .iter()
            .find(|path| Path::new(path).file_name() == Some(std::ffi::OsStr::new(&primary_name)))
            .unwrap_or(&manifest.huggingface_filename);
        let mapped = files
            .iter()
            .map(|path| AssetBundler::local_asset_path(path, primary_repo_path))
            .collect::<Result<Vec<_>, _>>()?;
        let mut unique = std::collections::HashSet::new();
        if mapped.iter().any(|path| !unique.insert(path.clone())) {
            return Err("Model bundle contains conflicting local asset destinations".into());
        }
        for (idx, rel_path) in files.iter().enumerate() {
            let local_name = mapped[idx].to_string_lossy();
            let dest = dir.join(&mapped[idx]);
            if dest.exists() {
                println!(
                    "   ├─ [{}/{}] Already on disk: {}",
                    idx + 1,
                    files.len(),
                    local_name
                );
                continue;
            }
            let url = if !manifest.huggingface_repo.is_empty() {
                HuggingFaceHub::asset_url(manifest, rel_path)
            } else {
                manifest.download_url.clone()
            };
            println!(
                "   ├─ [{}/{}] Downloading {}",
                idx + 1,
                files.len(),
                rel_path
            );
            if let Err(e) = FileDownloader::download_single_file(
                &client,
                &url,
                &dest,
                tx.clone(),
                abort.clone(),
            )
            .await
            {
                // Finished files and the `.part` stay, so running the pull again continues; this
                // is also how a download the user stopped is paused. `discard` removes them.
                return Err(format!("{}: {}", rel_path, e));
            }
        }

        let primary = dir.join(&primary_name);
        if !primary.exists() {
            return Err(format!(
                "primary weight file '{}' is missing; the model was not registered",
                primary_name
            ));
        }
        if primary
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        {
            Self::complete_onnx_assets(manifest, &primary, &client, tx.clone(), abort.clone())
                .await?;
        }
        Self::validate_package(&primary)?;
        if let Ok(json) = serde_json::to_string_pretty(manifest) {
            let _ = std::fs::write(dir.join("model_manifest.json"), json);
        }
        let entry = crate::models::registry::InstalledStateRegistry::entry_for_folder(
            &manifest.category,
            &dir,
            Some(&primary_name),
            &manifest.huggingface_repo,
        )
        .ok_or_else(|| format!("no weight file found in {}", dir.display()))?;
        if let Some(package) = entry
            .metadata
            .capabilities
            .as_ref()
            .filter(|p| !p.onnx_graphs.is_empty())
        {
            let missing = package.missing_onnx_assets();
            if !missing.is_empty() {
                return Err(format!(
                    "Required ONNX helper assets are missing: {}",
                    missing.join(", ")
                ));
            }
        }
        crate::models::registry::InstalledStateRegistry::register_model(entry)?;
        let _ = std::fs::remove_file(dir.join(Self::DOWNLOAD_META_FILE));
        Ok(primary)
    }

    /// Fetch only genuinely referenced/required helpers from this selected
    /// repository. An absent asset is an error, never another model's config.
    pub async fn complete_onnx_assets(
        manifest: &ModelManifest,
        primary: &Path,
        client: &reqwest::Client,
        tx: mpsc::Sender<DownloadEvent>,
        abort: Arc<AtomicBool>,
    ) -> Result<(), String> {
        let mut attempted = std::collections::BTreeSet::new();
        let mut tree = None;
        loop {
            let package = crate::capabilities::PackageCapabilities::inspect(primary)
                .map_err(|e| e.to_string())?;
            let missing = package.missing_onnx_assets();
            if missing.is_empty() {
                return Ok(());
            }
            if manifest.huggingface_repo.is_empty() {
                return Err(format!(
                    "ONNX assets missing and no repository is configured: {}",
                    missing.join(", ")
                ));
            }
            if tree.is_none() {
                tree = Some(
                    HuggingFaceHub::list_raw_tree_at(
                        &manifest.huggingface_repo,
                        HuggingFaceHub::manifest_revision(manifest),
                    )
                    .await?,
                );
            }
            let inventory = tree.as_ref().ok_or("Repository inventory missing")?;
            let dir = package
                .primary_file
                .parent()
                .ok_or("ONNX package directory missing")?;
            let source_primary = HuggingFaceHub::primary_repository_path(manifest);
            let graph_parent = Path::new(source_primary)
                .parent()
                .unwrap_or_else(|| Path::new(""));
            for asset in &missing {
                if !attempted.insert(asset.clone()) {
                    return Err(format!(
                        "ONNX helper completion made no progress for '{asset}'"
                    ));
                }
                if abort.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("ONNX helper download cancelled".into());
                }
                let beside_graph = graph_parent
                    .join(asset)
                    .to_string_lossy()
                    .replace('\\', "/");
                let external = package.onnx_graphs.iter().any(|graph| {
                    graph.external_files.iter().any(|file| {
                        Path::new(&graph.file)
                            .parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(file)
                            == Path::new(asset)
                    })
                });
                let candidates = if external || package.asset_contract.is_some() {
                    vec![beside_graph.as_str()]
                } else {
                    vec![asset.as_str(), beside_graph.as_str()]
                };
                let source = candidates
                    .into_iter()
                    .find(|candidate| {
                        inventory.iter().any(|item| {
                            item.path == *candidate && item.r#type.as_deref() == Some("file")
                        })
                    })
                    .ok_or_else(|| {
                        format!("Required ONNX asset '{asset}' is absent in selected repository")
                    })?;
                let local = AssetBundler::local_asset_path(source, source_primary)?;
                if local != Path::new(asset) {
                    return Err("ONNX helper destination does not match graph contract".into());
                }
                let url = HuggingFaceHub::asset_url(manifest, source);
                FileDownloader::download_single_file(
                    client,
                    &url,
                    &dir.join(local),
                    tx.clone(),
                    abort.clone(),
                )
                .await?;
            }
            // Newly fetched graph headers may reveal additional external weights.
            // Reinspect until complete; each repository-relative asset is attempted once.
        }
    }

    /// Cleans up incomplete .part and .lock files in blobs directory
    pub fn cleanup_partial_download(category: &str, repo_id: &str) -> Result<(), String> {
        let blobs_path = Self::model_dir(category, repo_id).join("blobs");
        if let Ok(entries) = std::fs::read_dir(&blobs_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path.extension().and_then(|s| s.to_str());
                if ext == Some("part") || ext == Some("lock") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        Ok(())
    }
}

/// The folders that downloads of this process write into now, however the download was named. A folder is
/// here twice when two downloads write into it.
static WRITING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

struct Writing(PathBuf);

impl Writing {
    fn folder(dir: &Path) -> PathBuf {
        dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
    }

    fn start(dir: &Path) -> Self {
        let dir = Self::folder(dir);
        WRITING.lock().unwrap_or_else(|e| e.into_inner()).push(dir.clone());
        Self(dir)
    }

    fn is(dir: &Path) -> bool {
        WRITING.lock().unwrap_or_else(|e| e.into_inner()).contains(&Self::folder(dir))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = writing.iter().position(|dir| *dir == self.0) { writing.swap_remove(at); }
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    #[test]
    fn a_folder_is_written_until_its_last_download_ends() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (Writing::start(dir.path()), Writing::start(&dir.path().join(".")));
        drop(first);
        assert!(ModelDownloader::refuse_if_installed(dir.path()).unwrap_err().contains("still being downloaded"));
        drop(second);
        assert!(!Writing::is(dir.path()));
        assert_eq!(ModelDownloader::refuse_if_installed(dir.path()), Ok(()));
    }

    #[test]
    fn download_meta_round_trip_and_invalid_rejected() {
        let dir = tempfile::tempdir().unwrap();
        ModelDownloader::write_download_meta(dir.path(), "owner/model:Q4_K_M", "Model Q4");
        assert_eq!(
            ModelDownloader::read_download_meta(dir.path()),
            Some(("owner/model:Q4_K_M".into(), "Model Q4".into()))
        );
        std::fs::write(dir.path().join(ModelDownloader::DOWNLOAD_META_FILE), "{bad").unwrap();
        assert_eq!(ModelDownloader::read_download_meta(dir.path()), None);
        std::fs::write(dir.path().join(ModelDownloader::DOWNLOAD_META_FILE), r#"{"id":"  "}"#).unwrap();
        assert_eq!(ModelDownloader::read_download_meta(dir.path()), None);
    }

    #[test]
    fn unregistered_scan_skips_download_meta_and_part_files() {
        let root = tempfile::tempdir().unwrap();
        let chat = root.path().join("chat");
        let part_dir = chat.join("unfinished-part");
        let meta_dir = chat.join("unfinished-meta");
        let ready_dir = chat.join("restored-model");
        std::fs::create_dir_all(&part_dir).unwrap();
        std::fs::create_dir_all(&meta_dir).unwrap();
        std::fs::create_dir_all(&ready_dir).unwrap();
        std::fs::write(part_dir.join("model.gguf.part"), b"abc").unwrap();
        std::fs::write(meta_dir.join("model.gguf"), b"abc").unwrap();
        ModelDownloader::write_download_meta(&meta_dir, "o/m:Q4", "M");
        let reg = crate::models::types::manifest::ModelRegistry::default();
        assert!(!crate::models::registry::InstalledStateRegistry::has_unregistered_folder(&reg, root.path()));
        std::fs::write(ready_dir.join("model.gguf"), b"gguf").unwrap();
        assert!(crate::models::registry::InstalledStateRegistry::has_unregistered_folder(&reg, root.path()));
    }
}
