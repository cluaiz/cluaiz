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
    let to_bin = |path: &Path| bin_for(path, own).and_then(|()| move_to_bin(path));
    delete_path_with(path, explicit_mode, crate::Settings::current().delete.mode, to_bin, permanent)
}

/// For a caller that has to stop or unload something before it deletes: the `NoBin` that `delete_with` would
/// answer to an explicit `Bin`, as far as it is known before (not: the thing is too large for the bin).
pub fn check_bin(path: &Path, explicit_mode: Option<DeleteMode>, own: bool) -> Result<(), DeleteError> {
    if explicit_mode == Some(DeleteMode::Bin) { bin_for(path, own) } else { Ok(()) }
}

fn bin_for(path: &Path, own: bool) -> Result<(), DeleteError> {
    if !own {
        return Err(DeleteError::NoBin("it belongs to another person than the user of this machine".into()));
    }
    has_bin(path)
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
fn has_bin(path: &Path) -> Result<(), DeleteError> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let data = set("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| set("HOME").map(|home| Path::new(&home).join(".local/share")));
    let emptied = set("XDG_CURRENT_DESKTOP").is_some()
        || data.as_ref().is_some_and(|data| data.join("Trash").is_dir())
        || ["/usr/share/xsessions", "/usr/share/wayland-sessions"].iter().any(|place| std::fs::read_dir(place).is_ok_and(|mut found| found.next().is_some()));
    if !emptied {
        return Err(DeleteError::NoBin("this machine has no desktop, so no bin that somebody empties".into()));
    }
    data.map_or_else(|| Err(DeleteError::NoBin("there is no home folder, so no bin".into())), |data| disk_has_bin(path, &data))
}

/// A thing on another disk than the home goes into the bin of its own disk, `.Trash-<user>` in the top
/// folder. Without that one, or where the thing cannot be moved out of its folder, the library copies it into
/// the home's bin: a model of 40 GB, onto a disk that may be full. Asked is what can be written, not who owns
/// it: a disk with NTFS or exFAT may show every file as root's.
#[cfg(all(unix, not(target_os = "macos")))]
fn disk_has_bin(path: &Path, data: &Path) -> Result<(), DeleteError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let no_bin = || DeleteError::NoBin("the disk it is on has no bin".into());
    let disk = |path: &Path| std::fs::metadata(path).ok().map(|found| found.dev());
    let folder = path.parent().unwrap_or(Path::new("/")).canonicalize()?;
    let own = disk(&folder);
    if data.ancestors().find_map(disk) == own {
        return Ok(());
    }
    if !can_change(&folder) {
        return Err(DeleteError::Denied(format!("{} cannot be changed", folder.display())));
    }
    let top = folder.ancestors().take_while(|folder| disk(folder) == own).last().ok_or_else(no_bin)?;
    let bin = top.join(format!(".Trash-{}", std::fs::metadata("/proc/self").map_err(|_| no_bin())?.uid()));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&bin);
    // `files` and `info` are made by the first thing that goes in
    let ready = std::fs::symlink_metadata(&bin).is_ok_and(|found| found.is_dir())
        && ["", "files", "info"].iter().map(|inner| bin.join(inner)).all(|folder| !folder.exists() || can_change(&folder));
    if ready { Ok(()) } else { Err(no_bin()) }
}

/// Whether this user may add and remove entries of `folder`
#[cfg(all(unix, not(target_os = "macos")))]
fn can_change(folder: &Path) -> bool {
    let name = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(folder.as_os_str()));
    // SAFETY: `name` ends with a zero byte and lives through the call, which only reads it
    name.is_ok_and(|name| unsafe { libc::access(name.as_ptr(), libc::W_OK | libc::X_OK) } == 0)
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn has_bin(_: &Path) -> Result<(), DeleteError> {
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn move_to_bin(path: &Path) -> Result<(), DeleteError> {
    trash::delete(path).map_err(classify_trash_error)
}

/// The call of `trash` 5.4.2 without the crate, which keeps only the translated text of the error and
/// drops its code. `NSFileManager` needs no permission and no desktop session, as the Finder does.
#[cfg(target_os = "macos")]
fn move_to_bin(path: &Path) -> Result<(), DeleteError> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let text = path.to_str().ok_or_else(|| DeleteError::Failed(format!("{} is no UTF-8 path", path.display())))?;
    let folder = std::fs::symlink_metadata(path)?.is_dir();
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(text), folder);
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| classify_macos_code(error.code() as i64, error.localizedDescription().to_string()))
}

/// FoundationErrors.h
#[cfg(any(target_os = "macos", test))]
fn classify_macos_code(code: i64, description: String) -> DeleteError {
    match code {
        // NSFeatureUnsupportedError: the volume has no Trash
        3328 => DeleteError::NoBin(description),
        // NSFileReadNoPermissionError, NSFileWriteNoPermissionError, NSFileWriteVolumeReadOnlyError
        257 | 513 | 642 => DeleteError::Denied(description),
        _ => DeleteError::Failed(description),
    }
}

/// sherrors.h
#[cfg(any(windows, test))]
fn classify_windows_os_code(code: i32, description: String) -> DeleteError {
    match code as u32 {
        // COPYENGINE_E_RECYCLE_{FORCE_NUKE, SIZE_TOO_BIG, PATH_TOO_LONG, BIN_NOT_FOUND}. Not 0x80270035,
        // RECYCLE_UNKNOWN_ERROR: there is a bin, and a delete without `mode` must not go on permanently
        0x8027_0036..=0x8027_0038 | 0x8027_003A => DeleteError::NoBin(description),
        // E_ACCESSDENIED, ERROR_SHARING_VIOLATION, COPYENGINE_E_ACCESS_DENIED_{SRC, DEST} and
        // COPYENGINE_E_SHARING_VIOLATION_{SRC, DEST}: also a file that another program holds open
        0x8007_0005 | 0x8007_0020 | 0x8027_0021 | 0x8027_0022 | 0x8027_0027 | 0x8027_0028 => DeleteError::Denied(description),
        _ => DeleteError::Failed(description),
    }
}

#[cfg(windows)]
fn classify_trash_error(error: trash::Error) -> DeleteError {
    match error {
        trash::Error::Os { code, description } => classify_windows_os_code(code, description),
        other => DeleteError::Failed(other.to_string()),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn classify_trash_text(description: &str) -> DeleteError {
    let lower = description.to_ascii_lowercase();
    const NO_BIN: [&str; 6] = [
        "neither the xdg_data_home nor the home environment variable was found",
        "could not find a valid 'home trash'", "the 'home trash' either does not exist",
        "neither '/proc/mounts' nor '/etc/mtab'", "no mount points were found",
        "mount points cannot be determined",
    ];
    if NO_BIN.iter().any(|needle| lower.contains(needle)) { DeleteError::NoBin(description.to_string()) } else { DeleteError::Failed(description.to_string()) }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn classify_trash_error(err: trash::Error) -> DeleteError {
    match err {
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
        assert!(matches!(check_bin(&root, Some(DeleteMode::Bin), false), Err(DeleteError::NoBin(_))));
        assert_eq!(check_bin(&root, None, false), Ok(()), "without a mode it goes permanently");
        assert!(root.is_dir());
        assert_eq!(delete_with(&root, None, false, remove_permanent), Ok(DeleteMode::Permanent));
        assert!(!root.exists());
    }

    #[test]
    fn only_a_missing_bin_counts_as_no_bin() {
        for code in [0x8027_0036_u32, 0x8027_0037, 0x8027_0038, 0x8027_003A] {
            assert!(matches!(classify_windows_os_code(code as i32, "x".into()), DeleteError::NoBin(_)), "{code:#x}");
        }
        // Extended attributes, an unknown error of the bin, the file is gone: never a permanent delete
        for code in [0x8027_0034_u32, 0x8027_0035, 0x8007_0002] {
            assert!(matches!(classify_windows_os_code(code as i32, "x".into()), DeleteError::Failed(_)), "{code:#x}");
        }
        for code in [0x8007_0005_u32, 0x8007_0020, 0x8027_0021, 0x8027_0027] {
            assert!(matches!(classify_windows_os_code(code as i32, "x".into()), DeleteError::Denied(_)), "{code:#x}");
        }
        assert!(matches!(classify_macos_code(3328, "x".into()), DeleteError::NoBin(_)));
        assert!(matches!(classify_macos_code(513, "x".into()), DeleteError::Denied(_)));
        assert!(matches!(classify_macos_code(4, "x".into()), DeleteError::Failed(_)));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_texts_of_a_missing_bin() {
        assert!(matches!(classify_trash_text("Neither the XDG_DATA_HOME nor the HOME environment variable was found"), DeleteError::NoBin(_)));
        assert!(matches!(classify_trash_text("permission denied"), DeleteError::Failed(_)));
    }

    /// `/dev/shm` is another disk than the temporary folder on the machines that test this; where it is not,
    /// both are the home's disk and there is nothing to see
    #[cfg(target_os = "linux")]
    #[test]
    fn another_disk_counts_with_a_bin_of_its_own() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let home = std::env::temp_dir();
        let folder = Path::new("/dev/shm").join(format!("cluaiz-del-disk-{}", std::process::id()));
        if std::fs::create_dir_all(&folder).is_err() || std::fs::metadata(&folder).unwrap().dev() == std::fs::metadata(&home).unwrap().dev() { return; }
        let thing = folder.join("model");
        std::fs::create_dir_all(&thing).unwrap();
        let bin = Path::new("/dev/shm").join(format!(".Trash-{}", std::fs::metadata(&thing).unwrap().uid()));
        let was = bin.exists();
        assert_eq!(disk_has_bin(&thing, &home), Ok(()), "its top folder can be written");
        assert_eq!(disk_has_bin(&thing, &home), Ok(()), "the second time as the first");
        assert!(bin.is_dir());
        assert!(matches!(disk_has_bin(&Path::new("/proc").join("version"), &home), Err(DeleteError::NoBin(_) | DeleteError::Denied(_))), "a disk that takes no bin");
        assert_eq!(disk_has_bin(&home.join("x"), &home.join("not/yet/there")), Ok(()), "the home's own disk");
        let rights = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        // Root may write everywhere, so these say nothing for it
        rights(&folder, 0o500);
        if !can_change(&folder) {
            assert!(matches!(disk_has_bin(&thing, &home), Err(DeleteError::Denied(_))), "it cannot be moved out of its folder");
            rights(&folder, 0o700);
            if !was {
                rights(&bin, 0o500);
                assert!(matches!(disk_has_bin(&thing, &home), Err(DeleteError::NoBin(_))), "a bin that cannot be written");
                rights(&bin, 0o700);
            }
        }
        rights(&folder, 0o700);
        std::fs::remove_dir_all(&folder).unwrap();
        if !was { let _ = std::fs::remove_dir(&bin); }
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
