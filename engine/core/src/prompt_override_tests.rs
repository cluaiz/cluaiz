use super::*;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

struct Home(PathBuf);
impl Home {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!("cluaiz-prompt-callback-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn path(&self) -> &Path { &self.0 }
}
impl Drop for Home {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

struct Primary {
    record: Mutex<Option<OverrideRecord>>,
    down: AtomicBool,
}

impl OverrideStore for Primary {
    fn load(&self, _: &Path, _: &str) -> Result<Option<OverrideRecord>, String> {
        if self.down.load(Ordering::SeqCst) { return Err("primary unavailable".into()); }
        Ok(self.record.lock().map_err(|error| error.to_string())?.clone())
    }
    fn save(&self, _: &Path, _: &str, record: &OverrideRecord) -> Result<(), String> {
        *self.record.lock().map_err(|error| error.to_string())? = Some(record.clone());
        Ok(())
    }
}

#[test]
fn primary_reads_do_not_use_stale_files() -> Result<(), Box<dyn std::error::Error>> {
    let home = Home::new()?;
    let mut store = Store::new(home.path());
    store.set("tools.hint", "native text")?;
    let primary = Arc::new(Primary { record: Mutex::new(Some(OverrideRecord::default())), down: AtomicBool::new(false) });
    store.override_store = Some(primary.clone());
    let empty = store.get_checked("tools.hint")?.ok_or("missing prompt")?;
    assert!(!empty.overridden);
    assert_ne!(empty.text, "native text");
    primary.save(home.path(), "tools.hint", &OverrideRecord { text: Some("database text".into()), history: vec![] })?;
    assert_eq!(store.get_checked("tools.hint")?.ok_or("missing prompt")?.text, "database text");
    primary.down.store(true, Ordering::SeqCst);
    assert_eq!(store.get_checked("tools.hint").err().as_deref(), Some("primary unavailable"));
    assert!(store.get_checked("unknown")?.is_none());
    // Render's existing error policy uses the embedded default, never stale native text.
    assert!(!store.get("tools.hint").ok_or("missing default")?.overridden);
    Ok(())
}

#[test]
fn native_selection_keeps_handwritten_overrides() -> Result<(), Box<dyn std::error::Error>> {
    let home = Home::new()?;
    let mut store = Store::new(home.path());
    store.set("tools.hint", "native text")?;
    store.override_store = Some(Arc::new(Primary { record: Mutex::new(None), down: AtomicBool::new(false) }));
    assert_eq!(store.get_checked("tools.hint")?.ok_or("missing prompt")?.text, "native text");
    Ok(())
}
