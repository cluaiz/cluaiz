//! `cluaiz restore <file>`: puts a backup made by CEP `system.backup` back into this home. It refuses
//! while this home's server answers, so no running Engine writes in the middle; what the home held
//! moves to `<part>.before-restore-<time>` first (`cluaiz_agents::memory::backup`).

use color_eyre::{eyre::eyre, Result};
use colored::Colorize;

pub async fn execute(file: &str) -> Result<()> {
    let perms = cluaiz_security::PermissionSchema::load();
    let host = std::env::var("CLUAIZ_HOST").unwrap_or_else(|_| perms.api_host.clone());
    let host = if host == "0.0.0.0" { "127.0.0.1".to_string() } else { host };
    let url = format!("http://{}:{}/health", host, cluaiz_api::api_port(&perms));
    let running = reqwest::Client::new().get(&url).timeout(std::time::Duration::from_secs(2)).send().await.is_ok();
    if running {
        return Err(eyre!("the server of this home answers at {url}: stop it first, then restore"));
    }
    let home = cluaiz_core::EnvironmentManager::current().global_dir;
    let path = std::path::PathBuf::from(file);
    let report = tokio::task::spawn_blocking(move || cluaiz_agents::memory::backup::restore(&home, &path))
        .await
        .map_err(|e| eyre!(e))?
        .map_err(|e| eyre!("{e:#}"))?;
    println!("  {} Restored {} files", "🗄️".green(), report.files);
    for aside in &report.moved_aside {
        println!("    the earlier copy is kept in {}", aside.display());
    }
    Ok(())
}
