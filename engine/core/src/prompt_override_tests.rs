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
        if self.down.load(Ordering::SeqCst) { return Err("primary unavailable".into()); }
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

#[test]
fn primary_writes_reset_and_history_share_one_record() -> Result<(), Box<dyn std::error::Error>> {
    let home = Home::new()?;
    let mut store = Store::new(home.path());
    store.set("tools.hint", "stale native text")?;
    let primary = Arc::new(Primary { record: Mutex::new(Some(OverrideRecord {
        text: Some("from another home".into()), history: vec![],
    })), down: AtomicBool::new(false) });
    store.override_store = Some(primary.clone());
    assert_eq!(store.set("tools.hint", "new text")?.text, "new text");
    assert_eq!(store.history("tools.hint")?[0].text, "from another home");
    assert_eq!(store.native_history("tools.hint")?[0].text, "from another home");
    assert_eq!(parse(&std::fs::read_to_string(home.path().join("prompts/tools.hint.md"))?).1, "new text");
    assert!(!store.reset("tools.hint")?.overridden);
    assert!(!home.path().join("prompts/tools.hint.md").exists());
    let history = store.history("tools.hint")?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].text, "new text");
    assert_eq!(history[1].text, "from another home");
    for i in 0..25 { store.set("tools.hint", &format!("version {i}"))?; }
    let history = store.history("tools.hint")?;
    assert_eq!(history.len(), 20);
    assert_eq!(history[0].text, "version 23");
    assert!(history.windows(2).all(|pair| pair[0].replaced_at != pair[1].replaced_at));
    let before = std::fs::read(home.path().join("prompts/tools.hint.md"))?;
    primary.down.store(true, Ordering::SeqCst);
    assert!(store.list_checked().is_err());
    assert!(store.history("tools.hint").is_err());
    assert!(store.set("tools.hint", "must not be written").is_err());
    assert!(store.reset("tools.hint").is_err());
    assert_eq!(std::fs::read(home.path().join("prompts/tools.hint.md"))?, before);
    Ok(())
}

#[test]
fn primary_history_keeps_literal_front_matter() -> Result<(), Box<dyn std::error::Error>> {
    let home = Home::new()?;
    let mut store = Store::new(home.path());
    let literal = "---\nname: literal\n---\nbody";
    store.override_store = Some(Arc::new(Primary { record: Mutex::new(Some(OverrideRecord {
        text: Some(literal.into()), history: vec![],
    })), down: AtomicBool::new(false) }));
    store.set("tools.hint", "replacement")?;
    assert_eq!(store.history("tools.hint")?[0].text, literal);
    assert_eq!(store.native_history("tools.hint")?[0].text, literal);
    Ok(())
}

struct RejectWrite;
impl OverrideStore for RejectWrite {
    fn load(&self, _: &Path, _: &str) -> Result<Option<OverrideRecord>, String> { Ok(Some(OverrideRecord::default())) }
    fn save(&self, _: &Path, _: &str, _: &OverrideRecord) -> Result<(), String> { Err("replica unavailable".into()) }
}

#[test]
fn callback_save_errors_report_the_partial_native_write() -> Result<(), Box<dyn std::error::Error>> {
    let home = Home::new()?;
    let mut store = Store::new(home.path());
    store.override_store = Some(Arc::new(RejectWrite));
    assert_eq!(store.set("tools.hint", "native already written").err().as_deref(), Some("replica unavailable"));
    assert_eq!(parse(&std::fs::read_to_string(home.path().join("prompts/tools.hint.md"))?).1, "native already written");
    assert!(!store.get_checked("tools.hint")?.ok_or("missing prompt")?.overridden);
    assert_eq!(store.reset("tools.hint").err().as_deref(), Some("replica unavailable"));
    assert!(!home.path().join("prompts/tools.hint.md").exists());
    Ok(())
}

#[test]
fn stored_record_limits_match_the_prompt_write_limits() {
    let mut record = OverrideRecord::default();
    assert!(record.validate().is_ok());
    record.text = Some("x".repeat(MAX_CHARS));
    assert!(record.validate().is_ok());
    record.text = Some("x".repeat(MAX_CHARS + 1));
    assert!(record.validate().is_err());
    record.text = None;
    record.history = vec![HistoryEntry { replaced_at:"20261209T000000.000Z".into(), text:"old".into() }; HISTORY_KEEP + 1];
    assert!(record.validate().is_err());
}
