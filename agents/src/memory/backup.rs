//! Backup and restore of a home: one zip of `memory/` (sessions with their vectors, notes, users,
//! organisations, activity), `config/` (settings, storage rules, keys), `workspace/` (the projects,
//! artifacts and agent files of Personal), `organisations/` (the same of each organisation) and
//! `CLUAIZ.md` (the rules for every project), with a `backup.json` manifest. A folder that only a link
//! leads to is not in it: it lies outside the home. Sessions kept in a database or an object store are
//! backed up by that store's own tools: the manifest names the stores the home uses.
//!
//! Logs are append-only and a line cut while it was being written is skipped on read
//! (`JsonlStore`), so a backup taken while the Engine runs is consistent up to its last whole lines.
//! Restore never overwrites: what the home held moves to `<name>.before-restore-<time>` first. Only the
//! parts that the backup holds move, so a backup of an older Engine leaves `workspace/` where it is.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// What is backed up, relative to the home
const PARTS: [&str; 5] = ["memory", "config", "workspace", "organisations", "CLUAIZ.md"];

/// Folders of a project that its tools make again from its files: large, and left out
const MADE_AGAIN: [&str; 4] = ["node_modules", "target", ".venv", "__pycache__"];

/// A session's saved KV cache (`memory/…/<session>/kv/`): large and rebuilt by the model, so left out unless asked
fn is_kv(path: &Path) -> bool {
    path.starts_with("memory") && path.components().any(|c| c.as_os_str() == "kv")
}

/// A folder in a project that is not worth its size in a backup (`MADE_AGAIN`)
fn is_made_again(path: &Path) -> bool {
    (path.starts_with("workspace") || path.starts_with("organisations")) && path.file_name().is_some_and(|name| MADE_AGAIN.iter().any(|one| name == *one))
}

/// A symbolic link, or on Windows a junction. Its target lies outside the home, or is met on its own path
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) || std::fs::read_link(path).is_ok()
}

/// What a backup wrote
#[derive(Debug, serde::Serialize)]
pub struct BackupReport {
    pub path: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// Stores of `config/storage.json` other than the built-in files: backed up by their own tools
    pub external_stores: Vec<String>,
}

/// Stores the home's storage rules name, other than the built-in files (kind and name only, no URL)
fn external_stores(home: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(home.join("config").join("storage.json")) else { return Vec::new() };
    let Ok(config) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    config["stores"]
        .as_object()
        .map(|stores| stores.iter().map(|(name, spec)| format!("{name} ({})", spec["kind"].as_str().unwrap_or("?"))).collect())
        .unwrap_or_default()
}

/// Writes `<dir>/cluaiz-backup-<utc time>.zip` of `home`; `with_kv` keeps the saved KV caches
pub fn create(home: &Path, dir: &Path, with_kv: bool) -> Result<BackupReport> {
    std::fs::create_dir_all(dir)?;
    // The time, and a few random letters so two backups in one millisecond do not share a name
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let path = dir.join(format!("cluaiz-backup-{}-{}.zip", chrono::Utc::now().format("%Y%m%d-%H%M%S"), &tag[..6]));
    let partial = path.with_extension("zip.part");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&partial)?);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let (mut files, mut bytes) = (0usize, 0u64);
    let dir_abs = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    for part in PARTS {
        let root = home.join(part);
        let mut stack = vec![root.clone()];
        while let Some(p) = stack.pop() {
            if std::fs::canonicalize(&p).is_ok_and(|c| c.starts_with(&dir_abs)) {
                continue; // the backups themselves
            }
            let rel = p.strip_prefix(home).unwrap_or(&p).to_path_buf();
            if !with_kv && is_kv(&rel) {
                continue;
            }
            // A part of the home may itself be a link to another disk, and that one is followed
            if p != root && !rel.starts_with("memory") && !rel.starts_with("config") && is_link(&p) {
                continue;
            }
            if p.is_dir() {
                if !is_made_again(&rel) {
                    stack.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|entry| entry.path()));
                }
                continue;
            }
            if !p.exists() {
                continue;
            }
            // Copied piece by piece: a project may hold a film
            let mut file = match std::fs::File::open(&p) {
                Ok(file) => file,
                Err(e) => {
                    tracing::warn!("⚠️ [Backup] {} not read ({e}); left out", rel.display());
                    continue;
                }
            };
            zip.start_file(rel.to_string_lossy().replace('\\', "/"), options.large_file(true))?;
            bytes += std::io::copy(&mut file, &mut zip).with_context(|| format!("{} not copied", rel.display()))?;
            files += 1;
        }
    }
    let external = external_stores(home);
    let manifest = json!({
        "format": 1,
        "created": chrono::Utc::now().to_rfc3339(),
        "engine": cluaiz_core::VERSION,
        "parts": PARTS,
        "with_kv": with_kv,
        "files": files,
        "bytes": bytes,
        "external_stores": external,
    });
    zip.start_file("backup.json", options)?;
    zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    zip.finish()?;
    std::fs::rename(&partial, &path)?;
    Ok(BackupReport { path, files, bytes, external_stores: external })
}

/// What a restore did
#[derive(Debug, serde::Serialize)]
pub struct RestoreReport {
    pub files: usize,
    /// Where each part the home held before went
    pub moved_aside: Vec<PathBuf>,
}

/// Restores a backup zip into `home`. What the home held of each part moves aside first.
pub fn restore(home: &Path, zip_path: &Path) -> Result<RestoreReport> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).with_context(|| format!("{} not opened", zip_path.display()))?)?;
    let manifest: Value = {
        let mut text = String::new();
        archive.by_name("backup.json").context("not a Cluaiz backup (no backup.json)")?.read_to_string(&mut text)?;
        serde_json::from_str(&text)?
    };
    anyhow::ensure!(manifest["format"] == 1, "backup format {} is not known to this Engine", manifest["format"]);
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let mut moved_aside = Vec::new();
    // A backup names its parts; one without them is of an Engine that knew only these two
    let named: Vec<&str> = manifest["parts"].as_array().map(|all| all.iter().filter_map(Value::as_str).collect()).unwrap_or_else(|| vec!["memory", "config"]);
    let parts: Vec<&str> = PARTS.into_iter().filter(|part| named.contains(part)).collect();
    for part in &parts {
        let at = home.join(part);
        if at.exists() {
            let aside = home.join(format!("{part}.before-restore-{stamp}"));
            std::fs::rename(&at, &aside).with_context(|| format!("{} not moved aside", at.display()))?;
            moved_aside.push(aside);
        }
    }
    let mut files = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue };
        if rel == Path::new("backup.json") || !parts.iter().any(|p| rel.starts_with(p)) {
            continue;
        }
        let out = home.join(&rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut std::fs::File::create(&out)?)?;
        files += 1;
    }
    Ok(RestoreReport { files, moved_aside })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_restores_every_file_and_moves_the_old_home_aside() {
        let home = std::env::temp_dir().join(format!("cluaiz-backup-test-{}", uuid::Uuid::new_v4().simple()));
        let s = home.join("memory/sessions/s1");
        std::fs::create_dir_all(s.join("kv")).unwrap();
        std::fs::write(s.join("events.jsonl"), "{\"a\":1}\n").unwrap();
        std::fs::write(s.join("kv/memory.bin"), vec![7u8; 1000]).unwrap();
        std::fs::create_dir_all(home.join("config")).unwrap();
        std::fs::write(home.join("config/storage.json"), r#"{"stores":{"pg":{"kind":"sql","url":"postgres://secret"}}}"#).unwrap();
        let report = create(&home, &home.join("backups"), false).unwrap();
        assert_eq!((report.files, report.external_stores.clone()), (2, vec!["pg (sql)".to_string()]));
        // A second backup leaves the first one out
        assert_eq!(create(&home, &home.join("backups"), true).unwrap().files, 3);
        std::fs::write(s.join("events.jsonl"), "changed").unwrap();
        let restored = restore(&home, &report.path).unwrap();
        assert_eq!(restored.files, 2);
        assert_eq!(std::fs::read_to_string(s.join("events.jsonl")).unwrap(), "{\"a\":1}\n");
        assert!(!s.join("kv").exists(), "the KV cache was not in the backup");
        assert_eq!(restored.moved_aside.len(), 2);
        assert_eq!(std::fs::read_to_string(restored.moved_aside[0].join("sessions/s1/events.jsonl")).unwrap(), "changed");
        let _ = std::fs::remove_dir_all(home);
    }

    fn put(home: &Path, rel: &str, text: &str) {
        let at = home.join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn read(home: &Path, rel: &str) -> Option<String> {
        std::fs::read_to_string(home.join(rel)).ok()
    }

    #[test]
    fn a_backup_holds_the_work_of_personal_and_of_every_organisation() {
        let home = std::env::temp_dir().join(format!("cluaiz-backup-test-{}", uuid::Uuid::new_v4().simple()));
        let kept = [
            "memory/sessions/s1/events.jsonl",
            "workspace/.agents/AGENTS.md",
            "workspace/shop-1a/.agents/project.json",
            "workspace/shop-1a/kv/notes.md",
            "workspace/shop-1a/target",
            "workspace/.artifact/a_1/artifact.json",
            "organisations/org_1/teams/team_1/team.json",
            "organisations/org_1/teams/team_1/.agents/memory/prices.md",
            "CLUAIZ.md",
        ];
        for rel in kept {
            put(&home, rel, rel);
        }
        for rel in ["workspace/shop-1a/node_modules/a/index.js", "organisations/org_1/projects/prj_1/target/debug/a", "models/big.gguf"] {
            put(&home, rel, "left out");
        }
        let outside = home.with_extension("outside");
        put(&outside, "secret.txt", "of another folder");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, home.join("workspace/linked")).unwrap();
        let report = create(&home, &home.join("backups"), false).unwrap();
        assert_eq!(report.files, kept.len());

        put(&home, "organisations/org_1/teams/team_1/team.json", "changed");
        let restored = restore(&home, &report.path).unwrap();
        assert_eq!((restored.files, restored.moved_aside.len()), (kept.len(), 4), "this home has no config");
        for rel in kept {
            assert_eq!(read(&home, rel).as_deref(), Some(rel));
        }
        assert_eq!(read(&home, "models/big.gguf").as_deref(), Some("left out"), "the models stay where they are");
        let _ = (std::fs::remove_dir_all(home), std::fs::remove_dir_all(outside));
    }

    /// A zip of Engine 0.4.0 has no work in it: the work of the home must not move away for it
    #[test]
    fn a_backup_of_an_older_engine_leaves_the_work_in_place() {
        let home = std::env::temp_dir().join(format!("cluaiz-backup-test-{}", uuid::Uuid::new_v4().simple()));
        put(&home, "memory/note.md", "now");
        put(&home, "workspace/shop-1a/plan.md", "plan");
        put(&home, "organisations/org_1/CLUAIZ.md", "rules");
        let path = home.join("old.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, text) in [("memory/note.md", "then"), ("workspace/shop-1a/plan.md", "not a part"), ("backup.json", r#"{"format":1,"parts":["memory","config"]}"#)] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let restored = restore(&home, &path).unwrap();
        assert_eq!((restored.files, restored.moved_aside.len()), (1, 1));
        assert_eq!(read(&home, "memory/note.md").as_deref(), Some("then"));
        assert_eq!(read(&home, "workspace/shop-1a/plan.md").as_deref(), Some("plan"));
        assert_eq!(read(&home, "organisations/org_1/CLUAIZ.md").as_deref(), Some("rules"));
        let _ = std::fs::remove_dir_all(home);
    }
}
