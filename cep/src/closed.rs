//! Which files and folders are the owner's alone: no scope and no root of another caller opens them,
//! except a folder named to it inside one ([`Closed::private`]).

use std::path::{Path, PathBuf};

/// Resolved (canonical) paths
#[derive(Debug, Clone, Default)]
pub struct Closed {
    /// For nobody, the owner included: the Engine alone keeps these files, and they are reached by their
    /// own methods, which know whose each one is
    pub sealed: Vec<PathBuf>,
    /// Never read or changed by anyone but the owner: what makes a caller the owner
    pub secret: Vec<PathBuf>,
    /// The owner's folders. A folder inside one is open again when `open` names it, or when it is one of the
    /// caller's own roots (a run's files, a folder the owner allowed an automation)
    pub private: Vec<PathBuf>,
    pub open: Vec<PathBuf>,
    /// Read by any caller that may read, changed only by the owner
    pub read_only: Vec<PathBuf>,
}

impl Closed {
    /// Whether `path` is hidden from a caller with these roots: the nearest folder that is named decides
    pub fn hides(&self, path: &Path, roots: &[PathBuf]) -> bool {
        let nearest = |list: &[PathBuf]| list.iter().filter(|folder| holds(folder, path)).map(|folder| folder.components().count()).max();
        self.seals(path)
            || self.secret.iter().any(|folder| holds(folder, path))
            || nearest(&self.private).is_some_and(|closed| nearest(&self.open).max(nearest(&self.read_only)).max(nearest(roots)).is_none_or(|open| open <= closed))
    }

    /// Whether something the owner's alone lies in the folder `path`
    pub fn hides_inside(&self, path: &Path) -> bool {
        self.secret.iter().chain(&self.private).any(|closed| holds(path, closed))
    }

    /// Whether `path` is closed to the owner too
    pub fn seals(&self, path: &Path) -> bool {
        self.sealed.iter().any(|folder| holds(folder, path))
    }

    /// Whether something closed to the owner too lies in the folder `path`
    pub fn seals_inside(&self, path: &Path) -> bool {
        self.sealed.iter().any(|closed| holds(path, closed))
    }

    pub fn keeps(&self, path: &Path) -> bool {
        self.read_only.iter().any(|folder| holds(folder, path))
    }
}

/// Whether `path` is `folder` or inside it. Windows and macOS do not tell names apart by case, and on
/// Windows `file::$DATA` is `file`.
pub fn holds(folder: &Path, path: &Path) -> bool {
    let name = |part: std::path::Component| {
        let text = part.as_os_str().to_string_lossy().into_owned();
        match part {
            std::path::Component::Normal(_) if cfg!(windows) => text.split(':').next().unwrap_or_default().trim_end_matches(['.', ' ']).to_lowercase(),
            _ if cfg!(any(windows, target_os = "macos")) => text.to_lowercase(),
            _ => text,
        }
    };
    let mut parts = path.components().map(name);
    folder.components().map(name).all(|part| parts.next().is_some_and(|other| other == part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_holds_itself_and_what_is_inside() {
        let folder = Path::new("/home/config");
        for inside in ["/home/config", "/home/config/permission.json", "/home/config/a/b"] {
            assert!(holds(folder, Path::new(inside)), "{inside}");
        }
        for outside in ["/home", "/home/configs/a", "/home/workspace/config/a", "/config/a"] {
            assert!(!holds(folder, Path::new(outside)), "{outside}");
        }
        assert_eq!(holds(folder, Path::new("/home/CONFIG/x")), cfg!(any(windows, target_os = "macos")));
        assert_eq!(holds(Path::new("/home/session.token"), Path::new("/home/session.token::$DATA")), cfg!(windows));
    }

    #[test]
    fn the_nearest_named_folder_decides() {
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let closed = Closed {
            sealed: paths(&["/home/workspace/.artifact"]),
            secret: paths(&["/home/session.token", "/home/config"]),
            private: paths(&["/home", "/home/workspace/saved"]),
            open: paths(&["/home/workspace"]),
            read_only: paths(&["/home/tools"]),
        };
        for hidden in ["/home", "/home/memory/a", "/home/new", "/home/config/a", "/home/workspace/saved/a", "/home/workspaces", "/home/workspace/.artifact", "/home/workspace/.artifact/a/b"] {
            assert!(closed.hides(Path::new(hidden), &[]), "{hidden}");
        }
        for seen in ["/", "/other", "/home/workspace", "/home/workspace/a/b", "/home/tools/a"] {
            assert!(!closed.hides(Path::new(seen), &[]), "{seen}");
        }
        // Not even for a caller whose root it is, and only this folder for the owner
        assert!(closed.hides(Path::new("/home/workspace/.artifact/a"), &paths(&["/home/workspace/.artifact/a"])));
        assert!(closed.seals(Path::new("/home/workspace/.artifact/a")) && !closed.seals(Path::new("/home/config")));
        assert!(closed.seals_inside(Path::new("/home/workspace")) && !closed.seals_inside(Path::new("/home/config")));
        // A root inside a private folder opens itself only; a wider one, or one on a secret, opens nothing
        let roots = paths(&["/home/memory/run", "/home/config", "/home", "/"]);
        assert!(!closed.hides(Path::new("/home/memory/run/file"), &roots));
        for hidden in ["/home/memory/other", "/home/config/a", "/home/logs"] {
            assert!(closed.hides(Path::new(hidden), &roots), "{hidden}");
        }
        for (folder, inside) in [("/", true), ("/home", true), ("/home/workspace", true), ("/home/workspace/a", false), ("/home/tools", false)] {
            assert_eq!(closed.hides_inside(Path::new(folder)), inside, "{folder}");
        }
        assert!(closed.keeps(Path::new("/home/tools/a")) && !closed.keeps(Path::new("/home/workspace/a")));
    }
}
