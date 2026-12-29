//! Scans Engine storage into the ten `storage.usage` kinds without following links or junctions.
use cluaiz_core::EnvironmentManager;
use cluaiz_models::types::manifest::ModelRegistryEntry;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::{fs, path::{Path, PathBuf}};
const MAX_LARGEST: usize = 20;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UsageKind {
    Models, Downloads, Engine, Backups, Chats, Artifacts, Projects, Media, Tools, Other,
}
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DiskInfo { pub name: String, pub total_bytes: u64, pub free_bytes: u64 }
#[derive(Debug, Clone, Serialize)]
pub(crate) struct KindUsage { pub kind: UsageKind, pub bytes: u64, pub count: Option<u64> }
#[derive(Debug, Clone, Serialize)]
pub(crate) struct LargestItem { pub id: String, pub name: String, pub bytes: u64 }
#[derive(Debug, Clone)]
pub(crate) struct UsageSnapshot {
    pub disk: Option<DiskInfo>,
    pub used_bytes: u64,
    pub counted_at: String,
    pub kinds: Vec<KindUsage>,
    pub largest: HashMap<UsageKind, Vec<LargestItem>>,
}
#[derive(Default)]
struct DirSum { bytes: u64, files: u64 }
fn is_link_or_junction(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() { return true; }
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; return meta.file_attributes() & 0x0400 != 0; }
    #[cfg(not(windows))]
    false
}
fn norm(path: &Path) -> PathBuf { fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()) }
/// `skip` holds resolved paths. The way down starts at a resolved path and follows no link, so every path
/// on it is resolved too.
fn walk_dir(root: &Path, skip: &HashSet<PathBuf>) -> DirSum {
    let mut sum = DirSum::default();
    let Ok(meta) = fs::symlink_metadata(root) else { return sum };
    if is_link_or_junction(&meta) { return sum; }
    if meta.is_file() { return DirSum { bytes: meta.len(), files: 1 }; }
    let mut stack = vec![norm(root)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if skip.contains(&path) { continue; }
            let Ok(m) = fs::symlink_metadata(&path) else { continue };
            if is_link_or_junction(&m) { continue; }
            if m.is_dir() { stack.push(path); } else if m.is_file() { sum.bytes += m.len(); sum.files += 1; }
        }
    }
    sum
}
fn json_str(path: &Path, key: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    val.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}
fn finish_top(mut items: Vec<LargestItem>) -> Vec<LargestItem> {
    items.retain(|i| i.bytes > 0);
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id)));
    items.truncate(MAX_LARGEST);
    items
}
fn disk_for(home: &Path) -> Option<DiskInfo> {
    // A resolved path of Windows starts with `\\?\`, a mount point does not
    let target = PathBuf::from(crate::cep::roots::display(&norm(home)));
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let d = disks.iter().filter(|d| target.starts_with(d.mount_point()) && d.total_space() > 0).max_by_key(|d| d.mount_point().as_os_str().len())?;
    let raw = d.mount_point().to_string_lossy();
    let name = if cfg!(windows) { raw.trim_end_matches('\\').to_string() } else { raw.into_owned() };
    Some(DiskInfo { name, total_bytes: d.total_space(), free_bytes: d.available_space() })
}
/// Each entry of `dir` is an item, except the Engine's own files there: names with a dot in front
fn scan_children(dir: &Path, skip: &HashSet<PathBuf>, label: impl Fn(&Path, &str) -> (String, String)) -> (DirSum, Vec<LargestItem>) {
    let (mut total, mut items) = (DirSum::default(), Vec::new());
    let Ok(entries) = fs::read_dir(norm(dir)) else { return (total, items) };
    for entry in entries.flatten() {
        let path = entry.path();
        if skip.contains(&path) { continue; }
        let Ok(m) = fs::symlink_metadata(&path) else { continue };
        if is_link_or_junction(&m) { continue; }
        let stem = entry.file_name().to_string_lossy().into_owned();
        let s = walk_dir(&path, skip);
        total.bytes += s.bytes;
        if stem.starts_with('.') { continue; }
        total.files += 1;
        let (id, name) = label(&path, &stem);
        items.push(LargestItem { id, name, bytes: s.bytes });
    }
    (total, finish_top(items))
}
pub(crate) fn scan_home(env: &EnvironmentManager, backup_dir: &Path) -> UsageSnapshot {
    let models = cluaiz_models::registry::InstalledStateRegistry::load().installed_models.into_values().collect();
    scan_home_with_models(env, backup_dir, models)
}
pub(crate) fn scan_home_with_models(env: &EnvironmentManager, backup_dir: &Path, models: Vec<ModelRegistryEntry>) -> UsageSnapshot {
    let (mut claimed, mut largest, mut kinds) = (HashSet::new(), HashMap::new(), Vec::with_capacity(10));
    let mut rec = |k, b, c, items: Vec<LargestItem>| { let top = finish_top(items); if !top.is_empty() { largest.insert(k, top); } kinds.push(KindUsage { kind: k, bytes: b, count: c }); };
    let (mut mb, mut mc, mut mi) = (0, 0, Vec::new());
    for e in models {
        let dir = PathBuf::from(&e.local_dir);
        let s = walk_dir(&dir, &claimed); claimed.insert(norm(&dir));
        mb += s.bytes; mc += 1;
        mi.push(LargestItem { name: json_str(&dir.join("model_manifest.json"), "name").unwrap_or_else(|| e.id.clone()), id: e.id, bytes: s.bytes });
    }
    rec(UsageKind::Models, mb, Some(mc), mi);
    let (mut db, mut dc, mut di) = (0, 0, Vec::new());
    for (cat, _) in cluaiz_models::registry::ModelVault::category_dirs() {
        let cd = env.models_dir().join(cat);
        let (s, mut items) = scan_children(&cd, &claimed, |p, st| cluaiz_models::ModelDownloader::read_download_meta(p).unwrap_or_else(|| (format!("{cat}/{st}"), st.into())));
        if let Ok(rd) = fs::read_dir(&cd) { for e in rd.flatten() { claimed.insert(norm(&e.path())); } }
        db += s.bytes; dc += s.files; di.append(&mut items);
    }
    rec(UsageKind::Downloads, db, Some(dc), di);
    let eng = walk_dir(&env.bin_dir(), &claimed); claimed.insert(norm(&env.bin_dir())); rec(UsageKind::Engine, eng.bytes, None, Vec::new());
    // The home may lie in the backup folder: it is no backup, and its parts count below
    let (homes, backups) = ([norm(&env.local_dir), norm(&env.global_dir)], norm(backup_dir));
    let (bk, bki) = if homes.contains(&backups) { (DirSum::default(), Vec::new()) } else {
        let skip = claimed.iter().chain(&homes).cloned().collect();
        scan_children(backup_dir, &skip, |_, s| (s.into(), s.into()))
    };
    if !homes.iter().any(|home| home.starts_with(&backups)) { claimed.insert(backups); }
    rec(UsageKind::Backups, bk.bytes, Some(bk.files), bki);
    let sess = env.global_dir.join("memory").join("sessions");
    let (ch, chi) = scan_children(&sess, &claimed, |p, s| (s.into(), json_str(&p.join("session.json"), "title").unwrap_or_else(|| s.into())));
    claimed.insert(norm(&sess)); rec(UsageKind::Chats, ch.bytes, Some(ch.files), chi);
    let ws = env.default_workspace_dir();
    let art_root = ws.join(cluaiz_agents::workspace::artifacts::FOLDER);
    let (art, arti) = scan_children(&art_root, &claimed, |p, s| (s.into(), json_str(&p.join("artifact.json"), "title").unwrap_or_else(|| s.into())));
    claimed.insert(norm(&art_root)); rec(UsageKind::Artifacts, art.bytes, Some(art.files), arti);
    // Files that chats and projects refer to: they count with the projects and are none
    let sources = ws.join(cluaiz_agents::workspace::sources::FOLDER);
    let src = walk_dir(&sources, &claimed); claimed.insert(norm(&sources));
    let (pj, pji) = scan_children(&ws, &claimed, |p, s| { let m = p.join(".agents").join("project.json"); (json_str(&m, "id").unwrap_or_else(|| s.into()), json_str(&m, "name").unwrap_or_else(|| s.into())) });
    claimed.insert(norm(&ws)); rec(UsageKind::Projects, pj.bytes + src.bytes, Some(pj.files), pji);
    let med_dir = env.local_dir.join("temp_media");
    let med = walk_dir(&med_dir, &claimed); claimed.insert(norm(&med_dir)); rec(UsageKind::Media, med.bytes, Some(med.files), Vec::new());
    let tools_dir = env.tools_dir();
    let (mut tc, mut ti) = (0, Vec::new());
    for sub in ["skills", "plugins", "mcp"] { let (s, mut items) = scan_children(&tools_dir.join(sub), &claimed, |_, s| (format!("{sub}/{s}"), s.into())); tc += s.files; ti.append(&mut items); }
    let ts = walk_dir(&tools_dir, &claimed); claimed.insert(norm(&tools_dir)); rec(UsageKind::Tools, ts.bytes, Some(tc), ti);
    let mut oth = walk_dir(&env.local_dir, &claimed);
    if norm(&env.global_dir) != norm(&env.local_dir) { oth.bytes += walk_dir(&env.global_dir, &claimed).bytes; }
    rec(UsageKind::Other, oth.bytes, None, Vec::new());
    UsageSnapshot { disk: disk_for(&env.local_dir), used_bytes: kinds.iter().map(|k| k.bytes).sum(), counted_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), kinds, largest }
}
#[cfg(test)]
#[path = "storage_usage_test.rs"]
mod tests;
