use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::terminal_runner::SandboxTerminalRunner;
use crate::tools::registry::SecurityMode;

/// Declarative execution configuration deserialized from a component's `package.json`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExecutionManifest {
    #[serde(rename = "type")]
    pub execution_type: Option<String>,
    pub scratch_dir: Option<String>,
    pub default_language: Option<String>,
    #[serde(default)]
    pub languages: HashMap<String, LanguageConfig>,
    pub command: Option<String>,
}

/// Language-specific command template and file extension
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LanguageConfig {
    pub cmd: String,
    pub ext: String,
}

/// Dynamic, zero-hardcoding multi-language script execution engine
pub struct DeclarativeScriptRunner;

/// What runs Python here, for `{python}` in a command. Many Linux and macOS systems have only `python3`,
/// and on Windows `python3` is often a stub that opens the Store.
fn python_command() -> &'static str {
    if cfg!(windows) {
        return "python";
    }
    let on_path = |name: &str| {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    };
    if on_path("python3") { "python3" } else { "python" }
}

impl DeclarativeScriptRunner {
    /// Executes a dynamic code script according to the declarative manifest specifications
    pub async fn execute(
        manifest: &ExecutionManifest,
        payload_str: &str,
        cwd_path: &Path,
        sec_mode: SecurityMode,
    ) -> Result<String> {
        Self::execute_with_tool_dir(manifest, payload_str, cwd_path, None, None, sec_mode).await
    }

    /// Executes a dynamic script with explicit tool_dir and function name interpolation support
    pub async fn execute_with_tool_dir(
        manifest: &ExecutionManifest,
        payload_str: &str,
        cwd_path: &Path,
        tool_dir: Option<&Path>,
        tool_fn: Option<&str>,
        sec_mode: SecurityMode,
    ) -> Result<String> {
        let mut parsed_payload: Value = serde_json::from_str(payload_str)
            .unwrap_or_else(|_| serde_json::json!({ "code": payload_str }));

        if let (Some(fn_name), Value::Object(ref mut map)) = (tool_fn, &mut parsed_payload) {
            // The function that was called, never one that its arguments name
            map.insert("_fn".to_string(), Value::String(fn_name.to_string()));
        }

        let default_lang = manifest.default_language.as_deref().unwrap_or("python");
        let requested_lang = parsed_payload.get("language")
            .or_else(|| parsed_payload.get("lang"))
            .and_then(|l| l.as_str())
            .unwrap_or(default_lang)
            .to_lowercase();

        let (cmd_template, ext, is_custom_cmd) = if let Some(ref explicit_cmd) = manifest.command {
            (explicit_cmd.clone(), "json".to_string(), true)
        } else {
            let (resolved_template, resolved_ext) = Self::resolve_language_config(manifest, &requested_lang);
            (resolved_template, resolved_ext, false)
        };

        let enriched_json = if is_custom_cmd && tool_fn.is_some() && parsed_payload.is_object() {
            Some(parsed_payload.to_string())
        } else {
            None
        };
        let content_to_write = if is_custom_cmd {
            enriched_json.as_deref().unwrap_or(payload_str)
        } else {
            parsed_payload.get("code")
                .or_else(|| parsed_payload.get("script"))
                .or_else(|| parsed_payload.get("input"))
                .and_then(|c| c.as_str())
                .unwrap_or(payload_str)
        };

        let scratch_name = manifest.scratch_dir.as_deref().unwrap_or("scratch");
        let temp_dir = cwd_path.join(scratch_name);
        let new_dir = !temp_dir.exists();
        let _ = std::fs::create_dir_all(&temp_dir);

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let script_file = temp_dir.join(format!("eval_{}.{}", timestamp, ext));
        // A call that ends at this moment may take the empty folder away
        if std::fs::write(&script_file, content_to_write).is_err() {
            std::fs::create_dir_all(&temp_dir)?;
            std::fs::write(&script_file, content_to_write)?;
        }

        let exe_suffix = std::env::consts::EXE_SUFFIX;
        let bin_file = temp_dir.join(format!("eval_{}{}", timestamp, exe_suffix));

        let tool_dir_str = tool_dir.map(|p| p.display().to_string()).unwrap_or_default();
        let command_line = cmd_template
            .replace("{python}", python_command())
            .replace("{tool_dir}", &tool_dir_str)
            .replace("{file}", &script_file.display().to_string())
            .replace("{bin}", &bin_file.display().to_string());

        tracing::info!("🚀 [ScriptRunner] Executing command: {}", command_line);

        let timeout_secs = parsed_payload.get("timeout")
            .and_then(|t| t.as_u64())
            .or(Some(30));

        // The tool's own settings, named in its `env`: the system environment first, then saved values
        let tool_env = tool_dir
            .map(|dir| {
                let id = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                let config_dir = cluaiz_core::EnvironmentManager::current().config_dir();
                crate::tool_env::values(&id, &crate::tool_env::manifest_in(dir), &config_dir)
            })
            .unwrap_or_default();
        let run_result = SandboxTerminalRunner::execute_with_env(
            &command_line,
            cwd_path,
            sec_mode,
            timeout_secs,
            &tool_env,
        ).await?;

        // Cleanup temporary files
        let _ = std::fs::remove_file(&script_file);
        if bin_file.exists() {
            let _ = std::fs::remove_file(&bin_file);
        }
        // Only the folder this call made, and only while it is empty
        if new_dir {
            let _ = std::fs::remove_dir(&temp_dir);
        }

        let output_json = serde_json::to_string_pretty(&run_result)?;
        Ok(output_json)
    }

    /// Resolves command template and file extension for a given language,
    /// checking the manifest first, then falling back to the standard multi-language matrix.
    pub fn resolve_language_config(manifest: &ExecutionManifest, lang: &str) -> (String, String) {
        let normalized = lang.trim().to_lowercase();

        // 1. Check explicit manifest declaration
        if let Some(cfg) = manifest.languages.get(&normalized) {
            return (cfg.cmd.clone(), cfg.ext.clone());
        }

        // 2. Fallback to comprehensive multi-language matrix
        match normalized.as_str() {
            "python" | "py" => ("{python} \"{file}\"".to_string(), "py".to_string()),
            "javascript" | "js" | "node" => ("node \"{file}\"".to_string(), "js".to_string()),
            "typescript" | "ts" => ("npx ts-node \"{file}\"".to_string(), "ts".to_string()),
            "powershell" | "ps1" => ("powershell -File \"{file}\"".to_string(), "ps1".to_string()),
            "pwsh" => ("pwsh -File \"{file}\"".to_string(), "ps1".to_string()),
            "bash" | "sh" => ("bash \"{file}\"".to_string(), "sh".to_string()),
            "rust" | "rs" => ("rustc \"{file}\" -o \"{bin}\" && \"{bin}\"".to_string(), "rs".to_string()),
            "go" | "golang" => ("go run \"{file}\"".to_string(), "go".to_string()),
            "c" => ("gcc \"{file}\" -o \"{bin}\" && \"{bin}\"".to_string(), "c".to_string()),
            "cpp" | "c++" => ("g++ \"{file}\" -o \"{bin}\" && \"{bin}\"".to_string(), "cpp".to_string()),
            "java" => ("java \"{file}\"".to_string(), "java".to_string()),
            "php" => ("php \"{file}\"".to_string(), "php".to_string()),
            "ruby" | "rb" => ("ruby \"{file}\"".to_string(), "rb".to_string()),
            "lua" => ("lua \"{file}\"".to_string(), "lua".to_string()),
            "r" => ("Rscript \"{file}\"".to_string(), "r".to_string()),
            custom => {
                // Generic fallback for any arbitrary command runner
                (format!("{} \"{{file}}\"", custom), "txt".to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("cluaiz-script-runner-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn call(cwd: &Path, args: &str) -> String {
        // Not `type`: PowerShell loads modules for a cmdlet, and on a GitHub runner that call ran into its 30 s limit
        let print = if cfg!(windows) { "[IO.File]::ReadAllText('{file}')" } else { "cat \"{file}\"" };
        let manifest = ExecutionManifest { command: Some(print.to_string()), ..Default::default() };
        DeclarativeScriptRunner::execute_with_tool_dir(&manifest, args, cwd, None, Some("read"), SecurityMode::AlwaysAllow).await.unwrap()
    }

    #[tokio::test]
    async fn arguments_do_not_choose_the_function() {
        let dir = Folder::new();
        let output = call(dir.0.as_path(), r#"{"_fn":"delete","path":"a"}"#).await;
        assert!(output.contains("read") && !output.contains("delete"), "{output}");
    }

    #[tokio::test]
    async fn the_scratch_folder_goes_unless_it_was_there_before() {
        let dir = Folder::new();
        call(dir.0.as_path(), "{}").await;
        assert!(!dir.0.as_path().join("scratch").exists());
        std::fs::create_dir(dir.0.as_path().join("scratch")).unwrap();
        call(dir.0.as_path(), "{}").await;
        assert!(dir.0.as_path().join("scratch").exists());
    }
}
