//! Process-isolated homes for tests that exercise global configured record stores.
use anyhow::Result;
pub fn run(name: &str) -> Result<bool> {
    if std::env::var("CLUAIZ_HOME_TEST_CHILD").ok().as_deref() == Some(name) { return Ok(true); }
    let home = std::env::temp_dir().join(format!("cluaiz-home-test-{}", uuid::Uuid::new_v4().simple()));
    let result = std::process::Command::new(std::env::current_exe()?)
        .args([name, "--exact", "--nocapture"])
        .env("CLUAIZ_HOME", &home).env("CLUAIZ_HOME_TEST_CHILD", name).output()?;
    let cleanup = if home.exists() { std::fs::remove_dir_all(home) } else { Ok(()) };
    assert!(result.status.success(), "{} {}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
    cleanup?;
    Ok(false)
}
