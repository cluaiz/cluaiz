//! Shared canonical filesystem paths for CEP and attachment consumers.
//! Moved from `handlers/fs_jail.rs`; authorization belongs to `Call::check_path`.

use cluaiz_agents::{memory::{directory, lock}, workspace::{artifacts, projects::Projects}};
use cluaiz_cep::{CepError, Closed, Principal};
use std::path::{Component, Path, PathBuf};

/// Resolve relative paths against the workspace, including not-yet-created writes.
/// Missing components are folded after the existing ancestor is canonicalized,
/// so `new/../../outside` cannot keep a misleading workspace prefix.
pub fn resolve(input: &str, workspace: &Path, write: bool) -> Result<PathBuf, CepError> {
    if input.is_empty() || input.contains('\0') {
        return Err(invalid("path", "A nonempty filesystem path is required"));
    }
    let raw = Path::new(input);
    if !raw.is_absolute()
        && matches!(
            raw.components().next(),
            Some(Component::Prefix(_) | Component::RootDir)
        )
    {
        return Err(invalid(
            "path",
            "Drive-relative and root-relative paths are ambiguous",
        ));
    }
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        workspace.join(raw)
    };
    match std::fs::canonicalize(&candidate) {
        Ok(path) => return Ok(local(path)),
        Err(error) if write && error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("resolve path", error)),
    }

    let mut ancestor = candidate.as_path();
    let mut resolved = loop {
        match std::fs::canonicalize(ancestor) {
            Ok(path) => break local(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| invalid("path", "Path has no existing ancestor"))?;
            }
            Err(error) => return Err(io_error("resolve ancestor", error)),
        }
    };
    let remainder = candidate
        .strip_prefix(ancestor)
        .map_err(|_| invalid("path", "Cannot resolve path relative to its ancestor"))?;
    for component in remainder.components() {
        match component {
            Component::CurDir => continue,
            Component::ParentDir => {
                if !resolved.pop() {
                    return Err(invalid("path", "Path escapes the filesystem root"));
                }
            }
            Component::Normal(name) => resolved.push(name),
            _ => return Err(invalid("path", "Unexpected absolute path component")),
        }
        // A later component can become existing again after `missing/..`.
        match std::fs::canonicalize(&resolved) {
            Ok(path) => resolved = local(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if std::fs::symlink_metadata(&resolved).is_ok() {
                    return Err(invalid(
                        "path",
                        "Cannot write through a dangling symbolic link",
                    ));
                }
            }
            Err(error) => return Err(io_error("resolve path component", error)),
        }
    }
    Ok(resolved)
}

/// An existing entry itself, without following it when it is a link (what `rm` / `mv` act on):
/// the parent is canonicalized, the last component is kept as it is.
pub fn resolve_entry(input: &str, workspace: &Path) -> Result<PathBuf, CepError> {
    let raw = Path::new(input);
    let Some(Component::Normal(name)) = raw.components().next_back() else {
        return Err(invalid("path", "The path must end in a file or folder name"));
    };
    let parent = raw.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let entry = resolve(&parent.to_string_lossy(), workspace, false)?.join(name);
    std::fs::symlink_metadata(&entry).map_err(|e| io_error("resolve path", e))?;
    Ok(entry)
}

/// A path of this machine written as a network share (`\\localhost\C$\...`, or a mapped drive) by its
/// local name, when it leads to the Cluaiz home or above it: the same file has one name in every check.
/// On macOS `/System/Volumes/Data/Users` is `/Users`.
fn local(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if !(cfg!(windows) && text.starts_with(r"\\?\UNC\") || cfg!(target_os = "macos") && text.starts_with("/System/Volumes/")) {
        return path;
    }
    let Ok(home) = std::fs::canonicalize(cluaiz_core::EnvironmentManager::current().global_dir) else { return path };
    let children = std::fs::read_dir(&home).into_iter().flatten().flatten().map(|entry| entry.path()).collect::<Vec<_>>();
    let named = path.ancestors().find_map(|shared| {
        let known = home.ancestors().chain(children.iter().map(PathBuf::as_path)).find(|known| same_file::is_same_file(shared, known).unwrap_or(false))?;
        Some(known.join(path.strip_prefix(shared).ok()?))
    });
    named.unwrap_or(path)
}

/// What is the owner's alone. The Cluaiz home holds the session token (it is the owner), the settings with
/// the API keys and provider keys, every user's chats, the logs and the backups, so another caller gets of
/// it only the workspace and the models, and may read the installed tools and the instructions of every
/// chat. The artifacts in the workspace are sealed: whose one is stands in its record, so not even the
/// owner opens them as files. Everything else in it is reached by its own methods, which know whose it is. Asked for at every
/// call, because folders of the home can be moved by a link and the backup folder is a setting.
pub fn closed() -> Closed { closed_to(directory::LOCAL_USER) }

/// What is locked now is closed to `user` as the artifacts are, and so is the file of the locks
fn closed_to(user: &str) -> Closed {
    let env = cluaiz_core::EnvironmentManager::current();
    let home = &env.global_dir;
    let full = |path: PathBuf| resolve(&path.to_string_lossy(), home, true).unwrap_or(path);
    // Its name in the workspace, and where a link in its place leads
    let mut sealed: Vec<PathBuf> = artifacts::roots().into_iter().chain(lock::folders(Some(user))).map(full).collect();
    sealed.push(full(env.default_workspace_dir()).join(artifacts::FOLDER));
    // Who is in a team and what it opens: changed with `orgs.update_team`, never as a file
    let homes = std::fs::read_dir(directory::homes_root()).into_iter().flatten().flatten();
    sealed.extend(homes.flat_map(|home| std::fs::read_dir(home.path().join("teams")).into_iter().flatten().flatten()).map(|team| full(team.path().join("team.json"))));
    let mut closed = Closed {
        sealed,
        secret: vec![home.join("session.token"), env.config_dir(), home.join("config"), home.join("backups")],
        private: vec![home.clone(), home.join("memory")],
        open: vec![env.default_workspace_dir(), env.models_dir()],
        read_only: vec![env.tools_dir(), home.join("CLUAIZ.md")],
    };
    // What the Engine reads of its own process (its environment, its memory)
    if cfg!(target_os = "linux") {
        closed.secret.push("/proc".into());
    }
    // A folder that was moved to another disk, with a link in its place
    for folder in [home.clone(), home.join("memory")] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let named = closed.open.iter().chain(&closed.read_only).any(|path| *path == entry.path());
            if !named && entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                closed.private.push(entry.path());
            }
        }
    }
    let backups = cluaiz_core::Settings::current().ops.backup_dir;
    if !backups.trim().is_empty() {
        let backups = full(backups.trim().into());
        // A folder above the home is not only for backups: what the home opens stays open
        match cluaiz_cep::closed::holds(&backups, &full(home.clone())) {
            true => closed.private.push(backups),
            false => closed.secret.push(backups),
        }
    }
    let stores = cluaiz_agents::memory::backends::config::StorageConfig::load().unwrap_or_default().stores;
    closed.secret.extend(stores.values().flat_map(|store| store.local_files()));
    for list in [&mut closed.secret, &mut closed.private, &mut closed.open, &mut closed.read_only] {
        list.iter_mut().for_each(|path| *path = full(std::mem::take(path)));
    }
    closed
}

/// [`closed`] for a caller. Of the organisations, whose folders are closed like the rest of the home, a user gets what
/// they have a role in: the organisation's own agent files, their teams, their own folder and the projects open to
/// them; a viewer only to read. The owner of this machine is not asked about here.
pub fn closed_for(caller: &Principal) -> Closed {
    let mut closed = closed_to(&caller.user);
    if caller.owner { return closed; }
    if let Err(error) = open_to(&caller.user, &mut closed) { tracing::warn!("The folders of a user's organisations stay closed: {error:#}"); }
    closed
}

fn open_to(user: &str, closed: &mut Closed) -> anyhow::Result<()> {
    let full = |path: PathBuf| std::fs::canonicalize(&path).map(local).unwrap_or(path);
    let mut give = |path: PathBuf, write: bool| if write { closed.open.push(full(path)) } else { closed.read_only.push(full(path)) };
    let mut inside = false;
    for org in directory::work_orgs()? {
        let Some(role) = org.role_of(user) else { continue };
        inside = true;
        let (admin, writes) = (org.is_admin(user), role != "viewer");
        if let Some(home) = directory::org_home(&org.id) { for name in [".agents", "CLUAIZ.md"] { give(home.join(name), admin); } }
        if let Some(own) = directory::user_home(&org.id, user) { give(own, true); }
        for team in org.teams.iter().filter(|team| admin || team.users.iter().any(|one| one == user)) {
            if let Some(home) = directory::team_home(&org.id, &team.id) { give(home, writes); }
        }
    }
    if !inside { return Ok(()); }
    for found in Projects::shared().list()? {
        if directory::is_personal_org(&found.project.org()) { continue; }
        if let Some(role) = found.project.role(user)? { give(found.folder, role != "viewer"); }
    }
    Ok(())
}

/// Human-readable output only: permission comparisons always use canonical paths.
pub fn display(path: &Path) -> String {
    let value = path.to_string_lossy();
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        value.strip_prefix(r"\\?\").unwrap_or(&value).to_owned()
    }
}

pub fn invalid(field: &str, message: &str) -> CepError {
    CepError::invalid_params(
        message,
        vec![serde_json::json!({"path": field, "message": message})],
        None,
    )
}

pub fn io_error(action: &str, error: std::io::Error) -> CepError {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => CepError::not_found("file_not_found", format!("{action}: {error}")),
        ErrorKind::AlreadyExists => CepError::conflict("file_exists", format!("{action}: {error}")),
        ErrorKind::PermissionDenied => CepError::new(
            cluaiz_cep::error::FORBIDDEN,
            format!("{action}: access denied"),
            Some(serde_json::json!({"type": "os_permission_denied"})),
        ),
        _ => CepError::unavailable("filesystem_error", format!("{action}: {error}")),
    }
}
