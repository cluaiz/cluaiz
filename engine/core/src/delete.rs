//! Shared file/folder deletion helper (`bin` via `trash`, or `permanent`) and its saved setting.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// How a delete removes a file or folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DeleteMode {
    #[default]
    Bin,
    Permanent,
}

impl DeleteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bin => "bin",
            Self::Permanent => "permanent",
        }
    }

    /// Where the thing is now, for a person who reads it
    pub fn place(self) -> &'static str {
        match self {
            Self::Bin => "it is in the Recycle Bin or Trash",
            Self::Permanent => "deleted permanently",
        }
    }
}

/// Saved setting (`delete` in `config/settings.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct DeleteSettings {
    pub mode: DeleteMode,
}

impl DeleteSettings {
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let obj = patch.as_object().ok_or("delete settings update must be a JSON object")?;
        crate::serving::merge_flat(self, obj)
    }
}

/// Why deleting a path failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteError {
    /// Explicit `bin` requested and no system bin accepts this path (nothing was deleted).
    NoBin(String),
    /// The system does not let the Engine delete it (nothing was deleted).
    Denied(String),
    Failed(String),
}

impl std::fmt::Display for DeleteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBin(msg) | Self::Denied(msg) | Self::Failed(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for DeleteError {}

impl From<std::io::Error> for DeleteError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::PermissionDenied => Self::Denied(error.to_string()),
            _ => Self::Failed(error.to_string()),
        }
    }
}

/// Deletes `path` using `explicit_mode`, or `Settings::current().delete.mode` when `None`.
/// Explicit `Bin` returns `NoBin` without deleting; omitted mode falls back to `Permanent` only on `NoBin`.
pub fn delete_path(path: &Path, explicit_mode: Option<DeleteMode>) -> Result<DeleteMode, DeleteError> {
    delete_with(path, explicit_mode, true, remove_permanent)
}

/// `delete_path` with a permanent removal of the caller's own. `own`: the thing belongs to the machine's
/// own user. What belongs to somebody else is never put into the bin, where the machine's user could read it.
pub fn delete_with(
    path: &Path,
    explicit_mode: Option<DeleteMode>,
    own: bool,
    permanent: impl FnOnce(&Path) -> Result<(), DeleteError>,
) -> Result<DeleteMode, DeleteError> {
    let to_bin = |path: &Path| match own {
        true => move_to_bin(path),
        false => Err(DeleteError::NoBin("it belongs to another person than the user of this machine".into())),
    };
    delete_path_with(path, explicit_mode, crate::Settings::current().delete.mode, to_bin, permanent)
}

pub(crate) fn delete_path_with(
    path: &Path,
    explicit_mode: Option<DeleteMode>,
    default_mode: DeleteMode,
    to_bin: impl FnOnce(&Path) -> Result<(), DeleteError>,
    permanent: impl FnOnce(&Path) -> Result<(), DeleteError>,
) -> Result<DeleteMode, DeleteError> {
    match explicit_mode.unwrap_or(default_mode) {
        DeleteMode::Permanent => { permanent(path)?; Ok(DeleteMode::Permanent) }
        DeleteMode::Bin => match to_bin(path) {
            Ok(()) => Ok(DeleteMode::Bin),
            Err(DeleteError::NoBin(_)) if explicit_mode.is_none() => { permanent(path)?; Ok(DeleteMode::Permanent) }
            Err(err) => Err(err),
        },
    }
}

/// Removes a file, a link itself (never its target) or a folder, in one try.
pub fn remove_once(path: &Path) -> std::io::Result<()> {
    let kind = std::fs::symlink_metadata(path)?.file_type();
    if kind.is_symlink() {
        // A link to a folder is a directory entry on Windows
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    } else if kind.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// `remove_once` up to three times: Windows keeps a file locked for a moment after it is closed.
pub fn remove_permanent(path: &Path) -> Result<(), DeleteError> {
    let failed = |e: std::io::Error| DeleteError::Failed(format!("could not delete {}: {e}", path.display()));
    for attempt in 1..=2 {
        match remove_once(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(path).is_err() => return Err(failed(e)),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500 * attempt)),
        }
    }
    remove_once(path).map_err(failed)
}

/// A server has nobody who empties a bin, so a delete there would never free the disk. The bin of a Linux
/// machine counts when it was used before or when a desktop is installed.
#[cfg(all(unix, not(target_os = "macos")))]
fn has_bin() -> bool {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let data = set("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| set("HOME").map(|home| Path::new(&home).join(".local/share")));
    set("XDG_CURRENT_DESKTOP").is_some()
        || data.is_some_and(|data| data.join("Trash").is_dir())
        || ["/usr/share/xsessions", "/usr/share/wayland-sessions"].iter().any(|place| std::fs::read_dir(place).is_ok_and(|mut found| found.next().is_some()))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn has_bin() -> bool {
    true
}

fn move_to_bin(path: &Path) -> Result<(), DeleteError> {
    if !has_bin() {
        return Err(DeleteError::NoBin("this machine has no desktop, so no bin that somebody empties".into()));
    }
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut bin = trash::TrashContext::new();
    // The default asks the Finder, which needs a permission from the user and a desktop session
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
    bin.delete(path).map_err(classify_trash_error)
}

fn classify_windows_os_code(code: i32, description: String) -> DeleteError {
    // sherrors.h: COPYENGINE_E_RECYCLE_{FORCE_NUKE,SIZE_TOO_BIG,PATH_TOO_LONG,BIN_NOT_FOUND}
    match code as u32 {
        0x8027_0034..=0x8027_0037 => DeleteError::NoBin(description),
        // E_ACCESSDENIED, COPYENGINE_E_ACCESS_DENIED_SRC
        0x8007_0005 | 0x8027_0021 => DeleteError::Denied(description),
        _ => DeleteError::Failed(description),
    }
}

fn classify_trash_text(description: &str) -> DeleteError {
    let lower = description.to_ascii_lowercase();
    const NO_BIN: [&str; 10] = [
        "neither the xdg_data_home nor the home environment variable was found",
        "could not find a valid 'home trash'", "the 'home trash' either does not exist",
        "neither '/proc/mounts' nor '/etc/mtab'", "no mount points were found",
        "mount points cannot be determined", "nsfeatureunsupportederror",
        "code=3328", "doesn't have a trash", "cannot be moved to the trash",
    ];
    if NO_BIN.iter().any(|needle| lower.contains(needle)) { DeleteError::NoBin(description.to_string()) } else { DeleteError::Failed(description.to_string()) }
}

fn classify_trash_error(err: trash::Error) -> DeleteError {
    match err {
        trash::Error::Os { code, description } if cfg!(windows) => classify_windows_os_code(code, description),
        trash::Error::Os { description, .. } | trash::Error::Unknown { description } => classify_trash_text(&description),
        trash::Error::FileSystem { path, source } => {
            let msg = format!("{}: {source}", path.display());
            let in_trash = path.components().any(|c| { let s = c.as_os_str().to_string_lossy(); s == ".Trash" || s.starts_with(".Trash-") || s == "Trash" });
            let no_bin = source.raw_os_error() == Some(18) || (in_trash && matches!(source.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound));
            match source.kind() {
                _ if no_bin => DeleteError::NoBin(msg),
                std::io::ErrorKind::PermissionDenied => DeleteError::Denied(msg),
                _ => DeleteError::Failed(msg),
            }
        }
        other => DeleteError::Failed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn settings_default_to_bin_and_reject_bad_patch() {
        let def = DeleteSettings::default();
        assert_eq!(def.mode, DeleteMode::Bin);
        let perm = def.merged_with(&serde_json::json!({"mode": "permanent"})).unwrap();
        assert_eq!(perm.mode, DeleteMode::Permanent);
        assert!(def.merged_with(&serde_json::json!({"mode": "ask"})).is_err());
        assert!(def.merged_with(&serde_json::json!({"extra": true})).is_err());
        assert!(def.merged_with(&serde_json::json!("bin")).is_err());
    }

    #[test]
    fn delete_path_matrix_explicit_and_fallback() {
        let path = Path::new("unused");
        // explicit bin ok -> Bin
        let perm_called = Cell::new(false);
        let went = delete_path_with(path, Some(DeleteMode::Bin), DeleteMode::Permanent, |_| Ok(()), |_| {
            perm_called.set(true);
            Ok(())
        });
        assert_eq!(went, Ok(DeleteMode::Bin));
        assert!(!perm_called.get());

        // explicit bin + NoBin -> Err(NoBin), never falls back
        let perm_called = Cell::new(false);
        let err = delete_path_with(
            path,
            Some(DeleteMode::Bin),
            DeleteMode::Bin,
            |_| Err(DeleteError::NoBin("too big".into())),
            |_| { perm_called.set(true); Ok(()) },
        );
        assert_eq!(err, Err(DeleteError::NoBin("too big".into())));
        assert!(!perm_called.get());

        // no explicit mode + default bin + NoBin -> falls back to Permanent
        let perm_called = Cell::new(false);
        let went = delete_path_with(
            path,
            None,
            DeleteMode::Bin,
            |_| Err(DeleteError::NoBin("no bin".into())),
            |_| { perm_called.set(true); Ok(()) },
        );
        assert_eq!(went, Ok(DeleteMode::Permanent));
        assert!(perm_called.get());

        // Failed never falls back to Permanent
        let perm_called = Cell::new(false);
        let err = delete_path_with(
            path,
            None,
            DeleteMode::Bin,
            |_| Err(DeleteError::Failed("locked".into())),
            |_| { perm_called.set(true); Ok(()) },
        );
        assert_eq!(err, Err(DeleteError::Failed("locked".into())));
        assert!(!perm_called.get());

        // explicit permanent skips bin
        let bin_called = Cell::new(false);
        let went = delete_path_with(
            path,
            Some(DeleteMode::Permanent),
            DeleteMode::Bin,
            |_| { bin_called.set(true); Ok(()) },
            |_| Ok(()),
        );
        assert_eq!(went, Ok(DeleteMode::Permanent));
        assert!(!bin_called.get());
    }

    #[test]
    fn a_thing_of_another_person_is_never_put_into_the_bin() {
        let root = std::env::temp_dir().join(format!("cluaiz-del-other-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(matches!(delete_with(&root, Some(DeleteMode::Bin), false, remove_permanent), Err(DeleteError::NoBin(_))));
        assert!(root.is_dir());
        assert_eq!(delete_with(&root, None, false, remove_permanent), Ok(DeleteMode::Permanent));
        assert!(!root.exists());
    }

    #[test]
    fn classifies_windows_hresults_and_unix_no_bin() {
        for code in [0x8027_0034_u32, 0x8027_0035, 0x8027_0036, 0x8027_0037] {
            assert!(matches!(classify_windows_os_code(code as i32, "x".into()), DeleteError::NoBin(_)));
        }
        assert!(matches!(classify_windows_os_code(0x8027_0005_u32 as i32, "in use".into()), DeleteError::Failed(_)));
        assert!(matches!(
            classify_trash_text("Neither the XDG_DATA_HOME nor the HOME environment variable was found"),
            DeleteError::NoBin(_)
        ));
        assert!(matches!(classify_trash_text("permission denied"), DeleteError::Failed(_)));
    }

    #[test]
    fn permanent_delete_removes_file_and_folder() {
        let root = std::env::temp_dir().join(format!("cluaiz-del-{}", std::process::id()));
        let dir = root.join("folder");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.bin");
        std::fs::write(&file, b"hello").unwrap();
        assert_eq!(delete_path(&dir, Some(DeleteMode::Permanent)), Ok(DeleteMode::Permanent));
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_fails_without_deleting() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("cluaiz-del-lock-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("held.bin");
        std::fs::write(&file, b"held").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert!(matches!(delete_path(&file, Some(DeleteMode::Permanent)), Err(DeleteError::Failed(_))));
        assert!(file.exists());
        drop(held);
        assert_eq!(delete_path(&file, Some(DeleteMode::Permanent)), Ok(DeleteMode::Permanent));
        let _ = std::fs::remove_dir_all(&root);
    }
}
