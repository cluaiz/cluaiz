use super::*;
use crate::test_fixtures::{config, primary, projector};

#[test]
fn test_registry_old_capability_snapshot_gains_shared_contract_without_file_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fast_ar_int4.onnx");
    crate::test_fixtures::onnx(&path, "hidden_states", "logits", None);
    std::fs::write(
        dir.path().join("runtime_manifest.json"),
        serde_json::to_vec(&crate::test_fixtures::asset_manifest()).unwrap(),
    )
    .unwrap();
    let mut entry =
        InstalledStateRegistry::entry_for_folder("tts", dir.path(), Some("fast_ar_int4.onnx"), "")
            .unwrap();
    entry.metadata.capabilities.as_mut().unwrap().asset_contract = None;
    let id = entry.id.clone();
    let mut reg = ModelRegistry {
        installed_models: [(id.clone(), entry)].into_iter().collect(),
    };
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(reg.installed_models[&id]
        .metadata
        .capabilities
        .as_ref()
        .unwrap()
        .asset_contract
        .is_some());
    assert!(!InstalledStateRegistry::refresh_capabilities(&mut reg));
}

fn legacy_registry(dir: &Path) -> ModelRegistry {
    serde_json::from_value(serde_json::json!({"installed_models":{"opaque":{
        "id":"opaque","category":"chat","format_type":"gguf","huggingface_repo":"",
        "local_dir":dir,"files":[{"name":"main.gguf","size_bytes":1,"is_primary":true}],
        "extra_files":["config.json"],"supported_tasks":["chat-completion"],"requires_gpu":false,
        "metadata":{"architecture":"opaque","parameters":"unknown","context_window":"unknown",
            "quantization":null,"bit_depth":null,"chat_template":null}
    }}}))
    .unwrap()
}

#[test]
fn test_registry_legacy_json_and_versioned_cache_preserve_records() {
    let dir = tempfile::tempdir().unwrap();
    primary(dir.path());
    let reg = legacy_registry(dir.path());
    assert!(reg.installed_models["opaque"]
        .metadata
        .capabilities
        .is_none());
    // The JSON is the only copy on disk; reading it back keeps every record and field
    let json_path = dir.path().join("registry.json");
    std::fs::write(&json_path, serde_json::to_vec(&reg).unwrap()).unwrap();
    let loaded = InstalledStateRegistry::read_snapshot_at(&json_path);
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&reg).unwrap()
    );
    assert_eq!(loaded.installed_models["opaque"].files[0].name, "main.gguf");
}

#[test]
fn test_registry_refresh_added_removed_projector_changed_config_and_primary() {
    let dir = tempfile::tempdir().unwrap();
    let path = primary(dir.path());
    let mut reg = legacy_registry(dir.path());
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(!InstalledStateRegistry::refresh_capabilities(&mut reg));
    config(dir.path());
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(reg.installed_models["opaque"]
        .supported_tasks
        .contains(&"multimodal-audio".into()));
    let helper = dir.path().join("renamed.gguf");
    projector(&helper, "32", true);
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(reg.installed_models["opaque"]
        .metadata
        .capabilities
        .as_ref()
        .unwrap()
        .projector
        .is_some());
    std::fs::remove_file(&helper).unwrap();
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(reg.installed_models["opaque"]
        .metadata
        .capabilities
        .as_ref()
        .unwrap()
        .projector
        .is_none());
    std::fs::write(
        dir.path().join("config.json"),
        r#"{"vision_config":null,"audio_config":null}"#,
    )
    .unwrap();
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(!reg.installed_models["opaque"]
        .supported_tasks
        .contains(&"multimodal-audio".into()));
    std::fs::copy(&path, dir.path().join("alternate.gguf")).unwrap();
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    reg.installed_models.get_mut("opaque").unwrap().files[0].name = "alternate.gguf".into();
    assert!(InstalledStateRegistry::refresh_capabilities(&mut reg));
    assert!(reg.installed_models["opaque"]
        .metadata
        .capabilities
        .as_ref()
        .unwrap()
        .primary_file
        .ends_with("alternate.gguf"));
    let bytes = serde_json::to_vec(&reg).unwrap();
    assert!(serde_json::from_slice::<ModelRegistry>(&bytes)
        .unwrap()
        .installed_models["opaque"]
        .metadata
        .capabilities
        .is_some());
    assert!(path.is_file());
}

#[test]
fn test_registry_primary_selection_excludes_named_helper() {
    let dir = tempfile::tempdir().unwrap();
    primary(dir.path());
    projector(&dir.path().join("mmproj-F16.gguf"), "32", true);
    let entry = InstalledStateRegistry::entry_for_folder("chat", dir.path(), None, "").unwrap();
    assert_eq!(
        entry
            .files
            .iter()
            .find(|file| file.is_primary)
            .unwrap()
            .name,
        "main.gguf"
    );
}

#[test]
fn test_selected_lookup_reads_new_registry_without_refreshing_unrelated_packages() {
    let dir = tempfile::tempdir().unwrap();
    let selected = dir.path().join("selected");
    std::fs::create_dir(&selected).unwrap();
    let primary = primary(&selected);
    let mut reg = legacy_registry(&selected);
    let mut unrelated = reg.installed_models["opaque"].clone();
    unrelated.id = "unrelated".into();
    unrelated.local_dir = dir.path().join("absent").to_string_lossy().into();
    reg.installed_models.insert(unrelated.id.clone(), unrelated);
    let json_path = dir.path().join("registry.json");
    let bytes = serde_json::to_vec(&reg).unwrap();
    std::fs::write(&json_path, &bytes).unwrap();
    let snapshot = InstalledStateRegistry::read_snapshot_at(&json_path);
    assert!(InstalledStateRegistry::find_in(&snapshot, "OPAQUE.gguf").is_some());
    assert_eq!(snapshot.installed_models.len(), 2);
    assert!(snapshot.installed_models["opaque"]
        .metadata
        .capabilities
        .is_none());
    assert_eq!(std::fs::read(&json_path).unwrap(), bytes);
    // Only the JSON exists on disk
    let files = std::fs::read_dir(dir.path()).unwrap().filter(|e| e.as_ref().unwrap().path().is_file()).count();
    assert_eq!(files, 1);
    reg.installed_models.get_mut("opaque").unwrap().id = "changed-id".into();
    std::fs::write(&json_path, serde_json::to_vec(&reg).unwrap()).unwrap();
    let changed = InstalledStateRegistry::read_snapshot_at(&json_path);
    assert!(InstalledStateRegistry::find_in(&changed, "changed-id").is_some());
    std::fs::remove_file(primary).unwrap();
    assert!(InstalledStateRegistry::find_in(&changed, "changed-id").is_none());
}

#[test]
fn a_registry_that_cannot_be_read_is_kept_aside_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let json_path = dir.path().join("model_registry.json");
    std::fs::write(&json_path, b"{ \"installed_models\": { broken").unwrap();
    let snapshot = InstalledStateRegistry::read_snapshot_at(&json_path);
    assert!(snapshot.installed_models.is_empty());
    assert!(!json_path.exists(), "the broken file is moved away");
    let kept: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("model_registry.json.broken-"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(dir.path().join(&kept[0])).unwrap(), b"{ \"installed_models\": { broken");
}

/// Run 115: readers during a model switch found an empty registry, set it aside and lost the saved
/// fields. Writers now use their own temporary file and a rename, so a reader at any moment parses
/// the whole registry and nothing is set aside.
#[test]
fn readers_during_writes_always_see_a_whole_registry() {
    let dir = tempfile::tempdir().unwrap();
    primary(dir.path());
    let mut reg = legacy_registry(dir.path());
    let mut second = reg.installed_models["opaque"].clone();
    second.id = "second".into();
    second.huggingface_repo = "owner/second-GGUF".into();
    reg.installed_models.insert(second.id.clone(), second);
    let json_path = dir.path().join("model_registry.json");
    InstalledStateRegistry::write_at(&json_path, &reg).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..100 {
                    InstalledStateRegistry::write_at(&json_path, &reg).unwrap();
                }
            });
        }
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..200 {
                    let read = InstalledStateRegistry::read_snapshot_at(&json_path);
                    assert_eq!(read.installed_models.len(), 2);
                    assert_eq!(read.installed_models["second"].huggingface_repo, "owner/second-GGUF");
                }
            });
        }
    });
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("model_registry.json."))
        .collect();
    assert!(left.is_empty(), "no temporary or set-aside file is left: {left:?}");
}

/// Every read of the registry asks this: a folder that is no model must not cost a full scan each time
#[test]
fn a_folder_that_is_no_model_is_looked_at_again_only_after_a_change() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("chat/only-projector");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mmproj-model.gguf"), b"gguf").unwrap();
    let mut reg = ModelRegistry::default();
    assert!(InstalledStateRegistry::has_unregistered_folder(&reg, root.path()));
    assert!(!InstalledStateRegistry::add_new_folders(&mut reg, root.path()));
    assert!(!InstalledStateRegistry::has_unregistered_folder(&reg, root.path()));
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(folder.join("model.gguf"), b"gguf").unwrap();
    assert!(InstalledStateRegistry::has_unregistered_folder(&reg, root.path()));
}
