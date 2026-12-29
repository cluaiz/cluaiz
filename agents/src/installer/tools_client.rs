use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use anyhow::Result;
use cluaiz_core::EnvironmentManager;
use crate::tools::registry::ToolsRegistry;

/// The official Cluaiz Tools registry
const OFFICIAL_REGISTRY: &str = "https://raw.githubusercontent.com/cluaiz/cluaiz-tools/main/registry.json";
/// How long to wait for a registry or download server to accept the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest gap between received bytes before a stalled download is abandoned.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

pub struct ToolsInstaller;

/// What a cache clear removed.
#[derive(Debug, Default, Clone, Copy)]
pub struct CacheClearReport {
    pub files: usize,
    pub bytes: u64,
}

/// Backward-compatibility alias
pub type ToolHubInstaller = ToolsInstaller;

impl ToolsInstaller {
    /// Installs a tool without asking anyone: what the user's mode allows is installed, and every
    /// question is answered no (see [`Self::plan_install`]). A required dependency that would have
    /// to be asked about stops the install; the error says to run it with `--yes`.
    pub async fn install_component(component_type: &str, component_id_raw: &str) -> Result<()> {
        let plan = Self::plan_install(component_type, component_id_raw).await?;
        let report = Self::install_with_plan(&plan, &super::plan::Approved::default()).await?;
        for line in &report {
            tracing::info!("📦 [ToolsEngine] {}", line);
        }
        Ok(())
    }

    /// What installing a tool will do in the user's mode: the tool, the tools it depends on
    /// (dependencies first), and the permissions each asks for. Nothing is installed.
    pub async fn plan_install(component_type: &str, component_id_raw: &str) -> Result<super::plan::InstallPlan> {
        use super::plan::{decide_tool, dependencies, plan_permissions, Choice, Need, PlannedTool};
        let component_id = component_id_raw.split('@').next().unwrap_or(component_id_raw);
        if !Self::is_valid_component_id(component_id) || Self::component_dir(component_type, component_id).is_none() {
            return Err(anyhow::anyhow!("Invalid {} name '{}'.", component_type, component_id_raw));
        }
        let mode = super::plan::mode_of(&cluaiz_security::PermissionSchema::load().agent_security_mode).to_owned();
        let client = Self::client()?;
        let root_key = format!("{component_type}:{component_id}");
        let root = Self::registry_manifest(&client, component_type, component_id).await?;

        let mut tools: Vec<PlannedTool> = Vec::new();
        let mut permissions = plan_permissions(&root_key, &root, &mode);
        let mut seen = std::collections::HashSet::from([root_key.clone()]);
        // Breadth first; reversed at the end so the deepest dependencies install first
        let mut queue = std::collections::VecDeque::from([(root_key, root)]);
        while let Some((parent, manifest)) = queue.pop_front() {
            for (kind, id, need, info) in dependencies(&manifest) {
                if !seen.insert(format!("{kind}:{id}")) {
                    continue;
                }
                let mut planned = PlannedTool { kind: kind.to_owned(), id: id.clone(), need, info, needed_by: parent.clone(), choice: Choice::Installed };
                if Self::is_installed(kind, &id) {
                    tools.push(planned);
                    continue;
                }
                if need == Need::Optional {
                    planned.choice = Choice::Suggest;
                    tools.push(planned);
                    continue;
                }
                let manifest = Self::registry_manifest(&client, kind, &id)
                    .await
                    .map_err(|e| anyhow::anyhow!("{parent} needs {kind} '{id}', which cannot be found: {e}"))?;
                let wants_sensitive = crate::permissions::declared(&manifest).iter().any(|p| p.sensitive);
                planned.choice = decide_tool(need, &mode, wants_sensitive);
                permissions.extend(plan_permissions(&planned.key(), &manifest, &mode));
                queue.push_back((planned.key(), manifest));
                tools.push(planned);
            }
        }
        tools.reverse();
        tools.push(PlannedTool {
            kind: component_type.to_owned(),
            id: component_id_raw.to_owned(),
            need: Need::Required,
            info: String::new(),
            needed_by: String::new(),
            choice: Choice::Install,
        });
        Ok(super::plan::InstallPlan { mode, tools, permissions })
    }

    /// Installs what the plan and the answers allow, dependencies first, then records the
    /// permissions that were asked about. Returns lines for the user: installed, permissions,
    /// skipped, suggested. A dependency that fails leaves the tool installed and names it.
    pub async fn install_with_plan(plan: &super::plan::InstallPlan, approved: &super::plan::Approved) -> Result<Vec<String>> {
        let resolved = plan.resolve(approved).map_err(|e| anyhow::anyhow!(e))?;
        let Some((root_kind, root_id)) = resolved.install.last().cloned() else {
            return Err(anyhow::anyhow!("Nothing to install."));
        };
        let mut report = Vec::new();
        let mut failed = Vec::new();
        for (kind, id) in &resolved.install[..resolved.install.len() - 1] {
            match Self::install_one(kind, id).await {
                Ok(()) => report.push(format!("installed {kind} '{id}'")),
                Err(e) => failed.push(format!("{kind} '{id}' ({e}; install it with `cluaiz {kind} install {id}`)")),
            }
        }
        Self::install_one(&root_kind, &root_id).await?;
        let root_bare = root_id.split('@').next().unwrap_or(&root_id).to_owned();
        report.push(format!("installed {root_kind} '{root_bare}'"));

        let config_dir = EnvironmentManager::current().config_dir();
        for (kind, id, permission, on) in &resolved.permissions {
            let id = id.split('@').next().unwrap_or(id);
            if let Err(e) = crate::permissions::set(&config_dir, kind, id, permission, *on) {
                tracing::warn!("⚠️ [ToolsEngine] Could not record permission {} for {} '{}': {}", permission, kind, id, e);
            }
            let state = if *on { "on" } else { "off" };
            report.push(format!("permission {permission} for {kind} '{id}': {state} (change it with `cluaiz {kind} permission {id} {permission} on|off`)"));
        }
        report.extend(resolved.skipped.iter().map(|s| format!("not installed, not approved: {s}")));
        report.extend(resolved.suggested.iter().map(|s| format!("could help: {s}")));
        if !failed.is_empty() {
            return Err(anyhow::anyhow!(
                "{} '{}' is installed, but these tools it needs could not be installed: {}",
                root_kind,
                root_bare,
                failed.join("; ")
            ));
        }
        Ok(report)
    }

    fn client() -> Result<reqwest::Client> {
        Ok(reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT).build()?)
    }

    /// A tool's `package.json` from the Cluaiz Tools registry
    async fn registry_manifest(client: &reqwest::Client, component_type: &str, component_id: &str) -> Result<serde_json::Value> {
        let registry_url = Self::get_registry_url().ok_or_else(|| anyhow::anyhow!("No Cluaiz Tools registry is set."))?;
        let base_url = match registry_url.strip_suffix("/registry.json") {
            Some(base) => base.to_owned(),
            None => registry_url.rsplit_once('/').map_or(registry_url.clone(), |(base, _)| base.to_owned()),
        };
        let registry_json = Self::fetch_json(client, &registry_url, "the Cluaiz Tools registry").await?;
        let route_category = if component_type == "mcp" { "mcp".to_string() } else { format!("{}s", component_type) };
        let family_path = registry_json
            .get("routing")
            .and_then(|routing| routing.get(&route_category))
            .and_then(|path| path.as_str())
            .ok_or_else(|| anyhow::anyhow!("The Cluaiz Tools registry at '{}' lists no '{}' category.", registry_url, route_category))?;
        let family_url = format!("{}/{}", base_url, family_path);
        let family_json = Self::fetch_json(client, &family_url, &format!("the Cluaiz Tools {} list", component_type)).await?;
        let package_path = family_json
            .get("items")
            .and_then(|items| items.get(component_id))
            .and_then(|p| p.as_str().or_else(|| p.get("path").and_then(|p| p.as_str())))
            .ok_or_else(|| anyhow::anyhow!("Component '{}' not found in Cluaiz Tools category '{}'.", component_id, component_type))?;
        let category_folder = family_path.split('/').next().unwrap_or(component_type);
        let package_url = format!("{}/{}/{}", base_url, category_folder, package_path);
        Self::fetch_json(client, &package_url, &format!("the package manifest for '{}'", component_id)).await
    }

    async fn install_one(component_type: &str, component_id_raw: &str) -> Result<()> {
        let (component_id, version) = if component_id_raw.contains('@') {
            let parts: Vec<&str> = component_id_raw.split('@').collect();
            (parts[0].to_string(), Some(parts[1].to_string()))
        } else {
            (component_id_raw.to_string(), None)
        };
        if !Self::is_valid_component_id(&component_id) {
            return Err(anyhow::anyhow!("Invalid {} name '{}'.", component_type, component_id_raw));
        }

        let env = EnvironmentManager::current();
        let _ = env.ensure_tools_dir();
        let component_dir = match component_type {
            "skill" => env.ensure_skills_dir().unwrap_or_else(|_| env.skills_dir()).join(&component_id),
            "plugin" => env.ensure_plugins_dir().unwrap_or_else(|_| env.plugins_dir()).join(&component_id),
            "mcp" => env.ensure_mcp_dir().unwrap_or_else(|_| env.mcp_dir()).join(&component_id),
            _ => return Err(anyhow::anyhow!("Unknown tool component type: {}", component_type)),
        };

        tracing::info!("📡 [ToolsEngine] Installing {} '{}'...", component_type, component_id);

        let registry_url_opt = Self::get_registry_url();
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()?;

        let mut download_url = String::new();
        let mut binary_download_url = String::new();
        let mut target_version = String::new();
        // The package manifest and where it was read from
        let mut package: Option<(serde_json::Value, String)> = None;

        if let Some(registry_url) = registry_url_opt {
            let base_url = if registry_url.ends_with("/registry.json") {
                registry_url.replace("/registry.json", "")
            } else {
                let mut parts: Vec<&str> = registry_url.split('/').collect();
                parts.pop();
                parts.join("/")
            };

            // Each step must succeed: guessing a version or a download address when Cluaiz Tools
            // cannot be read gives an error about the wrong file
            let registry_json = Self::fetch_json(&client, &registry_url, "the Cluaiz Tools registry").await?;
            let route_category = if component_type == "mcp" {
                "mcp".to_string()
            } else {
                format!("{}s", component_type)
            };
            let family_path = registry_json
                .get("routing")
                .and_then(|routing| routing.get(&route_category))
                .and_then(|path| path.as_str())
                .ok_or_else(|| anyhow::anyhow!("The Cluaiz Tools registry at '{}' lists no '{}' category.", registry_url, route_category))?;
            let family_url = format!("{}/{}", base_url, family_path);
            let family_json = Self::fetch_json(&client, &family_url, &format!("the Cluaiz Tools {} list", component_type)).await?;
            let package_path = family_json
                .get("items")
                .and_then(|items| items.get(&component_id))
                .and_then(|p| p.as_str().or_else(|| p.get("path").and_then(|p| p.as_str())))
                .ok_or_else(|| anyhow::anyhow!("Component '{}' not found in Cluaiz Tools category '{}'.", component_id, component_type))?;
            let category_folder = family_path.split('/').next().unwrap_or(component_type);
            let full_package_url = format!("{}/{}/{}", base_url, category_folder, package_path);
            let data = Self::fetch_json(&client, &full_package_url, &format!("the package manifest for '{}'", component_id)).await?;

            // Check version validity if user specified a version
            if let Some(ref req_ver) = version {
                if let Some(versions) = data.get("versions").and_then(|v| v.as_object()) {
                    if !versions.contains_key(req_ver) {
                        let available: Vec<&String> = versions.keys().collect();
                        return Err(anyhow::anyhow!(
                            "Version '{}' not found for '{}'. Available versions in Cluaiz Tools: {:?}",
                            req_ver,
                            component_id,
                            available
                        ));
                    }
                }
            }

            let ver = match &version {
                Some(ver) => ver.clone(),
                None => data
                    .get("latest_version")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("The package manifest for '{}' at '{}' has no latest_version.", component_id, full_package_url))?
                    .to_string(),
            };
            target_version = ver.clone();

            if let Some(v_data) = data.get("versions").and_then(|v| v.get(&ver)).and_then(|v| v.as_object()) {
                if let Some(url) = v_data.get("files").and_then(|f| f.get("file_directory")).and_then(|u| u.as_str()) {
                    download_url = url.to_string();
                }
                if let Some(os_obj) = v_data.get("os").and_then(|o| o.as_object()) {
                    let os_key = if cfg!(target_os = "windows") {
                        "windows"
                    } else if cfg!(target_os = "macos") {
                        "macos"
                    } else {
                        "linux"
                    };
                    if let Some(bin_url) = os_obj.get(os_key).and_then(|u| u.as_str()) {
                        binary_download_url = bin_url.to_string();
                    }
                }
            }
            package = Some((data, full_package_url));
        }
        if target_version.is_empty() {
            return Err(anyhow::anyhow!("No Cluaiz Tools registry is set, so '{}' cannot be found.", component_id));
        }

        // The release the tools builder makes, when package.json names no other address
        if download_url.is_empty() && !component_id.is_empty() {
            let ver = &target_version;
            let prefix = match component_type {
                "skill" => "skill",
                "plugin" => "plugin",
                "mcp" => "mcp",
                _ => "ext",
            };
            download_url = format!(
                "https://github.com/cluaiz/cluaiz-tools/releases/download/{}-{}-v{}/{}-files.zip",
                prefix, component_id, ver, component_id
            );
        }

        // A WebAssembly plugin is one file for every machine
        let is_wasm = component_type == "plugin"
            && package.as_ref().is_some_and(|(manifest, _)| manifest["build_type"] == "wasm");
        if is_wasm && binary_download_url.is_empty() {
            let ver = &target_version;
            binary_download_url = format!(
                "https://github.com/cluaiz/cluaiz-tools/releases/download/plugin-{}-v{}/{}_v{}.wasm",
                component_id, ver, component_id, ver
            );
        }
        let binary_declared = !binary_download_url.is_empty() && (is_wasm || !binary_download_url.contains("/releases/download/plugin-"));
        if binary_download_url.is_empty() && !component_id.is_empty() && component_type == "plugin" {
            let ver = &target_version;
            let (os_name, ext) = if cfg!(target_os = "windows") {
                ("windows_x64", "dll")
            } else if cfg!(target_os = "macos") {
                ("macos_arm64", "dylib")
            } else {
                ("linux_x64", "so")
            };
            binary_download_url = format!(
                "https://github.com/cluaiz/cluaiz-tools/releases/download/plugin-{}-v{}/{}_{}.{}",
                component_id, ver, component_id, os_name, ext
            );
        }

        if download_url.is_empty() {
            return Err(anyhow::anyhow!(
                "Package '{}' (version '{}') does not specify a valid download bundle in Cluaiz Tools.",
                component_id,
                target_version
            ));
        }

        // 1. Download the package ZIP bundle (manifest, SKILL.md, scripts)
        let resp = client.get(&download_url).send().await
            .map_err(|e| anyhow::anyhow!("Network request failed for '{}': {}", download_url, e))?;

        // A skill or MCP server without a release is its manifest and the files that lists. A
        // plugin has a built program, which only a release can provide.
        let repo_files = match &package {
            Some((manifest, url)) if resp.status() == reqwest::StatusCode::NOT_FOUND && component_type != "plugin" => {
                Some(Self::fetch_repo_files(&client, manifest, url, &target_version).await?)
            }
            _ => None,
        };
        let bytes = if repo_files.is_some() {
            Vec::new()
        } else {
            if !resp.status().is_success() {
                return Err(anyhow::anyhow!(
                    "Failed to download component bundle from '{}'. HTTP Status: {}",
                    download_url,
                    resp.status()
                ));
            }
            resp.bytes().await
                .map_err(|e| anyhow::anyhow!("Failed to read downloaded bytes: {}", e))?
                .to_vec()
        };

        // 2. Download the pre-compiled native binary. A binary declared in the package
        //    manifest is required; the conventional release URL is only a best-effort guess.
        let mut binary_bytes = None;
        if !binary_download_url.is_empty() {
            let fetched = match client.get(&binary_download_url).send().await {
                Ok(r) if r.status().is_success() => r.bytes().await
                    .map_err(|e| anyhow::anyhow!("Failed to read native binary from '{}': {}", binary_download_url, e)),
                Ok(r) => Err(anyhow::anyhow!("Failed to download native binary from '{}'. HTTP Status: {}", binary_download_url, r.status())),
                Err(e) => Err(anyhow::anyhow!("Network request failed for '{}': {}", binary_download_url, e)),
            };
            match fetched {
                Ok(b) => binary_bytes = Some(b),
                Err(e) if binary_declared => return Err(e),
                Err(e) => tracing::debug!("No native binary for {} '{}': {}", component_type, component_id, e),
            }
        }

        // 3. Unpack into a staging folder outside the scanned category folders, then swap it
        //    in, so a failed install never leaves an empty or half-written component behind
        //    and a failed update keeps the previously installed version.
        let staging_root = env.tools_dir().join(".staging");
        std::fs::create_dir_all(&staging_root)?;
        let stamp = format!(
            "{}-{}-{}",
            component_id,
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        );
        let staging_dir = staging_root.join(&stamp);
        let backup_dir = staging_root.join(format!("{}-previous", stamp));

        let staged = match &repo_files {
            Some(files) => Self::write_files(files, &staging_dir),
            None => Self::unpack_bundle(&bytes, binary_bytes.as_deref(), &component_id, is_wasm, &staging_dir),
        }
            .and_then(|_| {
                // The bundle may hold only the instructions; the manifest says what the plugin offers
                if let (Some((manifest, _)), false) = (&package, staging_dir.join("package.json").exists()) {
                    std::fs::write(staging_dir.join("package.json"), serde_json::to_vec_pretty(manifest)?)?;
                }
                Ok(())
            })
            .and_then(|_| {
                if component_type == "plugin" && !Self::has_program(&staging_dir, package.as_ref().map(|(manifest, _)| manifest)) {
                    return Err(anyhow::anyhow!(
                        "Plugin '{}' has no program this Engine can run (a library build is not one). Nothing was installed.",
                        component_id
                    ));
                }
                Ok(())
            })
            .and_then(|_| Self::swap_into_place(&staging_dir, &component_dir, &backup_dir));
        if let Err(e) = staged {
            if staging_dir.exists() {
                let _ = std::fs::remove_dir_all(&staging_dir);
            }
            return Err(e);
        }
        if component_type == "mcp" {
            // A running server of the previous version must not keep serving.
            crate::McpClient::stop_server(&component_dir).await;
        }

        // 4. Sync with filesystem and write tools_registry.json.
        //    The package is already in place, so a registry problem is logged, not fatal.
        match ToolsRegistry::load() {
            Ok(mut reg) => {
                if let Err(e) = reg.sync_with_filesystem() {
                    tracing::warn!("⚠️ [ToolsEngine] Registry sync after installing '{}' failed: {}", component_id, e);
                }
                if let Err(e) = reg.save() {
                    tracing::warn!("⚠️ [ToolsEngine] Registry save after installing '{}' failed: {}", component_id, e);
                }
            }
            Err(e) => tracing::warn!("⚠️ [ToolsEngine] Registry load after installing '{}' failed: {}", component_id, e),
        }

        tracing::info!("✅ [ToolsEngine] Successfully installed {} '{}'", component_type, component_id);
        Ok(())
    }

    /// A plugin runs as a child process: its manifest names how, or its folder holds a program
    fn has_program(folder: &Path, manifest: Option<&serde_json::Value>) -> bool {
        if manifest.is_some_and(|manifest| manifest.get("execution").is_some_and(|run| !run.is_null())) {
            return true;
        }
        std::fs::read_dir(folder).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.path().extension().is_some_and(|ext| ["wasm", "exe", "so", "py", "js"].iter().any(|program| ext.eq_ignore_ascii_case(program)))
            })
        })
    }

    /// The paths a package version lists under `files` (names or lists of names), once each
    fn listed_files(manifest: &serde_json::Value, version: &str) -> Vec<String> {
        fn walk(value: &serde_json::Value, found: &mut Vec<String>) {
            match value {
                serde_json::Value::String(path) if !found.contains(path) => found.push(path.clone()),
                serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
                serde_json::Value::Object(items) => items.values().for_each(|item| walk(item, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        walk(&manifest["versions"][version]["files"], &mut found);
        found
    }

    /// A path inside the package: no root, no drive, no `..`
    fn stays_inside(path: &str) -> bool {
        !path.is_empty() && Path::new(path).components().all(|part| matches!(part, Component::Normal(_)))
    }

    /// A JSON file from Cluaiz Tools, or an error that says whether the server was unreachable,
    /// refused, or sent something that is not JSON
    async fn fetch_json(client: &reqwest::Client, url: &str, what: &str) -> Result<serde_json::Value> {
        let resp = client.get(url).send().await.map_err(|e| {
            anyhow::anyhow!("Could not reach {} at '{}': {}. Check the internet connection, or a VPN or firewall that blocks GitHub, and try again.", what, url, e)
        })?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("Could not read {} at '{}'. HTTP Status: {}", what, url, resp.status()));
        }
        resp.json::<serde_json::Value>()
            .await
            .map_err(|e| anyhow::anyhow!("{} at '{}' is not valid JSON: {}", what, url, e))
    }

    /// A package read from the registry's folder: its manifest and every file it lists
    async fn fetch_repo_files(
        client: &reqwest::Client,
        manifest: &serde_json::Value,
        package_url: &str,
        version: &str,
    ) -> Result<Vec<(String, Vec<u8>)>> {
        let folder = package_url.rsplit_once('/').map_or(package_url, |(folder, _)| folder);
        let mut files = vec![("package.json".to_owned(), serde_json::to_vec_pretty(manifest)?)];
        for path in Self::listed_files(manifest, version) {
            if !Self::stays_inside(&path) {
                return Err(anyhow::anyhow!("The package lists a file outside its folder: '{}'", path));
            }
            let url = format!("{}/{}", folder, path);
            let resp = client.get(&url).send().await
                .map_err(|e| anyhow::anyhow!("Network request failed for '{}': {}", url, e))?;
            if !resp.status().is_success() {
                return Err(anyhow::anyhow!("Failed to download '{}'. HTTP Status: {}", url, resp.status()));
            }
            let bytes = resp.bytes().await
                .map_err(|e| anyhow::anyhow!("Failed to read '{}': {}", url, e))?;
            files.push((path, bytes.to_vec()));
        }
        Ok(files)
    }

    fn write_files(files: &[(String, Vec<u8>)], target_dir: &Path) -> Result<()> {
        for (path, bytes) in files {
            let file = target_dir.join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(file, bytes)?;
        }
        Ok(())
    }

    /// A component id must be one plain folder name, so it can never point at its
    /// category folder itself or outside it (`""`, `..`, `a/b`, drive prefixes).
    pub fn is_valid_component_id(id: &str) -> bool {
        let mut parts = Path::new(id).components();
        matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None))
    }

    /// Extracts the downloaded bundle (and native binary, if any) into `target_dir`.
    fn unpack_bundle(bundle: &[u8], binary: Option<&[u8]>, component_id: &str, is_wasm: bool, target_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(target_dir)?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bundle))
            .map_err(|e| anyhow::anyhow!("Downloaded archive is not a valid ZIP: {}", e))?;

        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let outpath: PathBuf = match file.enclosed_name() {
                Some(path) => target_dir.join(path),
                None => continue,
            };
            if file.is_dir() {
                std::fs::create_dir_all(&outpath)?;
            } else {
                if let Some(p) = outpath.parent() {
                    if !p.exists() {
                        std::fs::create_dir_all(p)?;
                    }
                }
                let mut outfile = std::fs::File::create(&outpath)?;
                std::io::copy(&mut file, &mut outfile)?;
            }
        }

        if let Some(bin_bytes) = binary {
            let bin_ext = if is_wasm { "wasm" } else if cfg!(target_os = "windows") { "dll" } else if cfg!(target_os = "macos") { "dylib" } else { "so" };
            std::fs::write(target_dir.join(format!("{}.{}", component_id, bin_ext)), bin_bytes)?;
        }
        Ok(())
    }

    /// Moves a fully staged package into `component_dir`. An existing version is moved
    /// aside first and restored if the new one cannot be put in place.
    fn swap_into_place(staging_dir: &Path, component_dir: &Path, backup_dir: &Path) -> Result<()> {
        if !component_dir.exists() {
            return std::fs::rename(staging_dir, component_dir).map_err(|e| {
                anyhow::anyhow!("Failed to move the new package into '{}': {}", component_dir.display(), e)
            });
        }

        std::fs::rename(component_dir, backup_dir).map_err(|e| {
            anyhow::anyhow!("Could not move the installed version at '{}' aside (is it in use?): {}", component_dir.display(), e)
        })?;
        if let Err(e) = std::fs::rename(staging_dir, component_dir) {
            if let Err(restore) = std::fs::rename(backup_dir, component_dir) {
                return Err(anyhow::anyhow!(
                    "Failed to move the new version into '{}' ({}), and restoring the previous version from '{}' also failed ({}).",
                    component_dir.display(), e, backup_dir.display(), restore
                ));
            }
            return Err(anyhow::anyhow!(
                "Failed to move the new version into '{}'; the previous version is kept: {}",
                component_dir.display(), e
            ));
        }
        if let Err(e) = std::fs::remove_dir_all(backup_dir) {
            tracing::warn!("⚠️ [ToolsEngine] Previous version left at '{}': {}", backup_dir.display(), e);
        }
        Ok(())
    }

    /// Installed folder of a component, or `None` for an unknown type or an invalid id.
    fn component_dir(component_type: &str, component_id: &str) -> Option<PathBuf> {
        if !Self::is_valid_component_id(component_id) {
            return None;
        }
        let env = EnvironmentManager::current();
        match component_type {
            "skill" => Some(env.skills_dir().join(component_id)),
            "plugin" => Some(env.plugins_dir().join(component_id)),
            "mcp" => Some(env.mcp_dir().join(component_id)),
            _ => None,
        }
    }

    /// True when the component's folder exists under its category folder.
    pub fn is_installed(component_type: &str, component_id: &str) -> bool {
        Self::component_dir(component_type, component_id).is_some_and(|dir| dir.is_dir())
    }

    /// Removes an installed component as `mode` says (none: the setting); tells how it went
    pub async fn remove_component(component_type: &str, component_id: &str, mode: Option<cluaiz_core::DeleteMode>) -> Result<cluaiz_core::DeleteMode> {
        let component_dir = Self::component_dir(component_type, component_id).ok_or_else(|| {
            anyhow::anyhow!("Invalid {} name '{}'.", component_type, component_id)
        })?;
        if !component_dir.is_dir() {
            return Err(anyhow::anyhow!("{} '{}' is not installed.", component_type, component_id));
        }
        cluaiz_core::check_bin(&component_dir, mode, true)?;
        if component_type == "mcp" {
            crate::McpClient::stop_server(&component_dir).await;
        }
        let went = cluaiz_core::delete_path(&component_dir, mode)?;
        crate::permissions::forget(&EnvironmentManager::current().config_dir(), component_type, component_id);

        if let Ok(mut reg) = ToolsRegistry::load() {
            let _ = reg.sync_with_filesystem();
            let _ = reg.save();
        }

        tracing::info!("🗑️ [ToolsEngine] Removed {} '{}'", component_type, component_id);
        Ok(went)
    }

    pub fn list_installed_components(component_type: &str) -> Result<Vec<String>> {
        let env = EnvironmentManager::current();
        let base_dir = match component_type {
            "skill" => env.skills_dir(),
            "plugin" => env.plugins_dir(),
            "mcp" => env.mcp_dir(),
            _ => return Err(anyhow::anyhow!("Unknown tool component type: {}", component_type)),
        };

        let mut items = Vec::new();
        if base_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(base_dir) {
                for entry in entries.flatten() {
                    if entry.path().is_dir() {
                        items.push(entry.file_name().to_string_lossy().to_string());
                    }
                }
            }
        }
        Ok(items)
    }

    pub fn list_component_cache(component_type: &str) -> Result<String> {
        let items = Self::list_installed_components(component_type)?;
        Ok(format!("Cached {} components: {:?}", component_type, items))
    }

    /// Deletes cached files in each component's `.cache` folder (the same folder the
    /// component file listing measures). `all` removes every cached file; otherwise only
    /// temporary ones (`temp_*`, `*.tmp`). The installed component itself is never removed.
    pub fn clear_component_cache(component_type: &str, target: Option<String>, all: bool, _force: bool) -> Result<CacheClearReport> {
        let items = match target {
            Some(id) => {
                if !Self::is_installed(component_type, &id) {
                    return Err(anyhow::anyhow!("{} '{}' is not installed.", component_type, id));
                }
                vec![id]
            }
            None => Self::list_installed_components(component_type)?,
        };

        let mut report = CacheClearReport::default();
        for item in items {
            let Some(cache_dir) = Self::component_dir(component_type, &item).map(|dir| dir.join(".cache")) else {
                continue;
            };
            let Ok(entries) = std::fs::read_dir(&cache_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(metadata) = entry.metadata() else { continue };
                if !metadata.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if !all && !(name.starts_with("temp_") || name.ends_with(".tmp")) {
                    continue;
                }
                std::fs::remove_file(entry.path())?;
                report.files += 1;
                report.bytes += metadata.len();
            }
        }
        Ok(report)
    }

    /// The Cluaiz Tools registry installs come from: `manifest_url` under `web.tools` (or
    /// `tools`; `hub` is the old name) in the Cluaiz config folder's `package.json`, else the
    /// official registry. Only the config folder counts: a `package.json` in the folder a command
    /// runs in (a cloned project, say) never chooses where tools are downloaded from.
    pub fn registry_url() -> String {
        Self::get_registry_url().unwrap_or_else(|| OFFICIAL_REGISTRY.to_string())
    }

    fn get_registry_url() -> Option<String> {
        let env = EnvironmentManager::current();

        let candidates: [PathBuf; 1] = [env.config_dir().join("package.json")];
        for p in &candidates {
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(&p) {
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                        // Check "tools" first, then "hub" as backward-compatibility fallback
                        if let Some(url) = json.get("web").and_then(|w| w.get("tools").or_else(|| w.get("hub"))).and_then(|h| h.get("manifest_url")).and_then(|u| u.as_str()) {
                            return Some(url.to_string());
                        }
                        if let Some(url) = json.get("tools").or_else(|| json.get("hub")).and_then(|h| h.get("manifest_url")).and_then(|u| u.as_str()) {
                            return Some(url.to_string());
                        }
                    }
                }
            }
        }

        Some(OFFICIAL_REGISTRY.to_string())
    }
}

#[cfg(test)]
mod package_file_tests {
    use super::ToolsInstaller;
    use serde_json::json;

    #[test]
    fn a_plugin_needs_a_program() {
        let dir = std::env::temp_dir().join(format!("cluaiz-plugin-program-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), "x").unwrap();
        std::fs::write(dir.join("library.dll"), "x").unwrap();
        assert!(!ToolsInstaller::has_program(&dir, Some(&json!({"build_type": "native"}))));
        assert!(ToolsInstaller::has_program(&dir, Some(&json!({"execution": {"command": "node"}}))));
        std::fs::write(dir.join("logic.wasm"), "x").unwrap();
        assert!(ToolsInstaller::has_program(&dir, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn listed_files_are_found_once_and_stay_inside() {
        let manifest = json!({"versions": {"1.0.0": {"updated_at": "x", "files": {"skill": "SKILL.md", "icon": "a/i.svg", "assets": ["a/i.svg", "a/r.md"]}}, "2.0.0": {"files": {}}}});
        let mut got = ToolsInstaller::listed_files(&manifest, "1.0.0");
        got.sort();
        assert_eq!(got, ["SKILL.md", "a/i.svg", "a/r.md"]);
        assert!(ToolsInstaller::listed_files(&manifest, "2.0.0").is_empty());
        assert!(ToolsInstaller::stays_inside("a/r.md"));
        assert!(!ToolsInstaller::stays_inside("../x"));
        assert!(!ToolsInstaller::stays_inside("/etc/x"));
        assert!(!ToolsInstaller::stays_inside(""));
    }
}
