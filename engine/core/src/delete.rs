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
    Failed(String),
}

impl std::fmt::Display for DeleteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBin(msg) | Self::Failed(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for DeleteError {}

/// Deletes `path` using `explicit_mode`, or `Settings::current().delete.mode` when `None`.
/// Explicit `Bin` returns `NoBin` without deleting; omitted mode falls back to `Permanent` only on `NoBin`.
pub fn delete_path(path: &Path, explicit_mode: Option<DeleteMode>) -> Result<DeleteMode, DeleteError> {
    delete_path_with(path, explicit_mode, crate::Settings::current().delete.mode, move_to_bin, remove_permanent)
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

/// Removes a file, symlink, or folder permanently (3 tries for transient Windows locks).
pub fn remove_permanent(path: &Path) -> Result<(), DeleteError> {
    let mut last_error = None;
    for attempt in 1..=3 {
        let meta = std::fs::symlink_metadata(path).map_err(|e| DeleteError::Failed(format!("could not inspect {}: {e}", path.display())))?;
        let res = if meta.is_dir() && !meta.file_type().is_symlink() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        match res {
            Ok(()) => return Ok(()),
            Err(e) => { last_error = Some(e); std::thread::sleep(std::time::Duration::from_millis(500 * attempt)); }
        }
    }
    Err(DeleteError::Failed(format!("could not delete {}: {}", path.display(), last_error.map(|e| e.to_string()).unwrap_or_else(|| "unknown error".into()))))
}

fn move_to_bin(path: &Path) -> Result<(), DeleteError> {
    trash::delete(path).map_err(classify_trash_error)
}

fn classify_windows_os_code(code: i32, description: String) -> DeleteError {
    // sherrors.h: COPYENGINE_E_RECYCLE_{FORCE_NUKE,SIZE_TOO_BIG,PATH_TOO_LONG,BIN_NOT_FOUND}
    if matches!(code as u32, 0x8027_0034..=0x8027_0037) { DeleteError::NoBin(description) } else { DeleteError::Failed(description) }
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
            if no_bin { DeleteError::NoBin(msg) } else { DeleteError::Failed(msg) }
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
