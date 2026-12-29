use super::*;
use cluaiz_core::EnvironmentMode;

fn env_at(root: &Path) -> EnvironmentManager {
    EnvironmentManager { mode: EnvironmentMode::Testing, local_dir: root.to_path_buf(), global_dir: root.to_path_buf() }
}

fn write_sized(path: &Path, len: usize) {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).unwrap(); }
    fs::write(path, vec![1u8; len]).unwrap();
}

#[test]
fn empty_home_counts_zero_across_all_ten_kinds() {
    let root = tempfile::tempdir().unwrap();
    let env = env_at(root.path());
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    assert_eq!(snap.used_bytes, 0);
    assert_eq!(snap.kinds.len(), 10);
    assert!(snap.kinds.iter().all(|k| k.bytes == 0));
    assert!(snap.largest.is_empty());
}

#[test]
fn every_kind_sums_exactly_without_double_counting() {
    let root = tempfile::tempdir().unwrap();
    let env = env_at(root.path());
    let model_dir = env.models_dir().join("chat/m1");
    write_sized(&model_dir.join("w.gguf"), 100);
    fs::write(model_dir.join("model_manifest.json"), r#"{"name":"Model One"}"#).unwrap();
    let model_meta_len = fs::metadata(model_dir.join("model_manifest.json")).unwrap().len();
    let model: ModelRegistryEntry = serde_json::from_value(serde_json::json!({
        "id": "m1", "category": "chat", "format_type": "gguf", "huggingface_repo": "",
        "local_dir": model_dir, "files": [{"name": "w.gguf", "size_bytes": 100, "is_primary": true}],
        "extra_files": [], "supported_tasks": [], "requires_gpu": false,
        "metadata": {"architecture": "llama", "parameters": "1B", "context_window": "2048",
                     "quantization": null, "bit_depth": null, "chat_template": null}
    })).unwrap();
    let dl_dir = env.models_dir().join("chat/dl1");
    write_sized(&dl_dir.join("a.part"), 200);
    cluaiz_models::ModelDownloader::write_download_meta(&dl_dir, "o/r:Q4", "DL One");
    let dl_meta_len = fs::metadata(dl_dir.join(cluaiz_models::ModelDownloader::DOWNLOAD_META_FILE)).unwrap().len();
    write_sized(&env.bin_dir().join("cluaiz"), 300);
    write_sized(&root.path().join("backups/b1.zip"), 400);
    write_sized(&root.path().join("memory/sessions/s1/events.jsonl"), 500);
    write_sized(&env.default_workspace_dir().join(".artifact/a1/page.html"), 600);
    write_sized(&env.default_workspace_dir().join("p1/code.rs"), 700);
    write_sized(&env.local_dir.join("temp_media/img.png"), 800);
    write_sized(&env.tools_dir().join("skills/sk1/run.py"), 900);
    write_sized(&root.path().join("logs/app.log"), 1000);

    let snap = scan_home_with_models(&env, &root.path().join("backups"), vec![model]);
    let by = |k| snap.kinds.iter().find(|r| r.kind == k).unwrap();
    assert_eq!(by(UsageKind::Models).bytes, 100 + model_meta_len);
    assert_eq!(by(UsageKind::Downloads).bytes, 200 + dl_meta_len);
    assert_eq!(by(UsageKind::Engine).bytes, 300);
    assert_eq!(by(UsageKind::Engine).count, None);
    assert_eq!(by(UsageKind::Backups).bytes, 400);
    assert_eq!(by(UsageKind::Chats).bytes, 500);
    assert_eq!(by(UsageKind::Artifacts).bytes, 600);
    assert_eq!(by(UsageKind::Projects).bytes, 700);
    assert_eq!(by(UsageKind::Media).bytes, 800);
    assert_eq!(by(UsageKind::Tools).bytes, 900);
    assert_eq!(by(UsageKind::Other).bytes, 1000);
    assert_eq!(by(UsageKind::Other).count, None);
    assert_eq!(snap.used_bytes, snap.kinds.iter().map(|k| k.bytes).sum::<u64>());
    assert_eq!(snap.largest[&UsageKind::Models][0].name, "Model One");
    assert_eq!(snap.largest[&UsageKind::Downloads][0].id, "o/r:Q4");
}

#[test]
fn largest_caps_at_twenty_descending() {
    let root = tempfile::tempdir().unwrap();
    let env = env_at(root.path());
    for i in 1..=25usize {
        write_sized(&root.path().join(format!("backups/b{i:02}.zip")), i * 10);
    }
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    let top = &snap.largest[&UsageKind::Backups];
    assert_eq!(top.len(), 20);
    assert_eq!(top[0].bytes, 250);
    assert_eq!(top[19].bytes, 60);
}

#[test]
fn linked_project_external_folder_is_not_counted() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_sized(&outside.path().join("huge.bin"), 50_000);
    let env = env_at(root.path());
    let pj = env.default_workspace_dir().join("linked-1/.agents/project.json");
    fs::create_dir_all(pj.parent().unwrap()).unwrap();
    let meta = serde_json::json!({"id": "linked-1", "name": "Linked", "kind": "linked", "path": outside.path()});
    fs::write(&pj, meta.to_string()).unwrap();
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    assert!(snap.used_bytes < 5_000);
}

#[cfg(unix)]
#[test]
fn symlink_to_outside_folder_is_never_followed() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_sized(&outside.path().join("huge.bin"), 50_000);
    let env = env_at(root.path());
    fs::create_dir_all(env.default_workspace_dir()).unwrap();
    std::os::unix::fs::symlink(outside.path(), env.default_workspace_dir().join("escape")).unwrap();
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    assert_eq!(snap.used_bytes, 0);
}

#[cfg(windows)]
#[test]
fn junction_to_outside_folder_is_never_followed() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_sized(&outside.path().join("huge.bin"), 50_000);
    let env = env_at(root.path());
    fs::create_dir_all(env.default_workspace_dir()).unwrap();
    let link = env.default_workspace_dir().join("escape");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J", &link.to_string_lossy(), &outside.path().to_string_lossy()])
        .status()
        .unwrap();
    assert!(status.success());
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    assert_eq!(snap.used_bytes, 0);
}

#[test]
fn concurrent_file_removal_does_not_abort_scan() {
    let root = tempfile::tempdir().unwrap();
    let env = env_at(root.path());
    for i in 0..50usize { write_sized(&root.path().join(format!("logs/f{i}.log")), 128); }
    let target = root.path().join("logs");
    let handle = std::thread::spawn(move || {
        for i in 0..50usize { let _ = fs::remove_file(target.join(format!("f{i}.log"))); }
    });
    let snap = scan_home_with_models(&env, &root.path().join("backups"), Vec::new());
    handle.join().unwrap();
    assert_eq!(snap.kinds.len(), 10);
}

#[test]
fn a_home_inside_the_backup_folder_counts_once() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    write_sized(&home.join("logs/a.log"), 300);
    write_sized(&root.path().join("old.zip"), 50);
    for (place, bytes) in [(root.path().to_path_buf(), 350), (home.clone(), 300)] {
        let snap = scan_home_with_models(&env_at(&home), &place, Vec::new());
        assert_eq!(snap.used_bytes, bytes, "{place:?}");
    }
}

#[test]
fn the_disk_of_the_home_is_found() {
    let home = tempfile::tempdir().unwrap();
    let disk = disk_for(home.path()).expect("the disk of the temporary folder");
    assert!(disk.total_bytes >= disk.free_bytes && disk.total_bytes > 0 && !disk.name.is_empty());
}
