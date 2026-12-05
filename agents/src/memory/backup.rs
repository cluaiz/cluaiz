//! Backup and restore of a home: one zip of `memory/` (sessions with their vectors, notes, users,
//! organisations, activity) and `config/` (settings, storage rules, keys), with a `backup.json`
//! manifest. Sessions kept in a database or an object store are backed up by that store's own tools: the
//! manifest names the stores the home uses.
//!
//! Logs are append-only and a line cut while it was being written is skipped on read
//! (`JsonlStore`), so a backup taken while the Engine runs is consistent up to its last whole lines.
//! Restore never overwrites: what the home held moves to `<name>.before-restore-<time>` first.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// What is backed up, relative to the home
const PARTS: [&str; 2] = ["memory", "config"];

/// A session's saved KV cache (`<session>/kv/`): large and rebuilt by the model, so left out unless asked
fn is_kv(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "kv")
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
        while let Some(at) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&at) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if std::fs::canonicalize(&p).is_ok_and(|c| c.starts_with(&dir_abs)) {
                    continue; // the backups themselves
                }
                let rel = p.strip_prefix(home).unwrap_or(&p).to_path_buf();
                if !with_kv && is_kv(&rel) {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let mut data = Vec::new();
                if std::fs::File::open(&p).and_then(|mut f| f.read_to_end(&mut data)).is_err() {
                    tracing::warn!("⚠️ [Backup] {} not read; left out", rel.display());
                    continue;
                }
                zip.start_file(rel.to_string_lossy().replace('\\', "/"), options)?;
                zip.write_all(&data)?;
                files += 1;
                bytes += data.len() as u64;
            }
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
    for part in PARTS {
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
        if rel == Path::new("backup.json") || !PARTS.iter().any(|p| rel.starts_with(p)) {
            continue;
        }
        let out = home.join(&rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        std::fs::write(&out, data)?;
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
}
