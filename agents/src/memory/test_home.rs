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

/// Removes a test's folder. A dropped queue does not wait for its background sender, which may finish one
/// last pass and write into the folder while it is being removed ("Directory not empty"), so this tries again
/// for a short time. Any other error, and a folder that stays in use, still fails the test.
pub(crate) fn remove_folder(dir: impl AsRef<std::path::Path>) -> std::io::Result<()> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty && std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            done => return done,
        }
    }
}
