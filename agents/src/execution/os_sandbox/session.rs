//! The host session's sockets, hidden from a bubblewrap command.
//!
//! `--ro-bind / /` keeps every file read-only, but a read-only bind does not stop `connect()` on a
//! unix socket. Without these masks a confined tool reached, by path, the session bus (with its
//! secret service), `gnupg/S.gpg-agent` and the keyring's SSH socket under `/run/user/<uid>`
//! although `~/.gnupg` and `~/.ssh` are hidden, and the Docker or Podman socket, which gives a
//! user in the `docker` group root on the host. Seatbelt and AppContainer are not covered here
//! (README, Pending).

use std::path::{Path, PathBuf};

use super::SandboxPolicy;

/// Variables that point a program at the host session (the session bus, the Wayland and X11
/// displays, the SSH agent). Unset inside bubblewrap only; an unconfined command keeps them.
pub(super) const HOST_SESSION_VARS: [&str; 4] = ["DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "DISPLAY", "SSH_AUTH_SOCK"];

/// Container engine sockets: whoever can write to one can start a privileged container
const ENGINE_SOCKETS: [&str; 3] = ["/run/docker.sock", "/var/run/docker.sock", "/run/podman/podman.sock"];

/// Every user's runtime folder (`/run/user/<uid>`)
const RUN_USER: &str = "/run/user";

/// What the host looks like, so the choice is tested with a fake one
pub(super) struct Host<'a> {
    /// The host's `XDG_RUNTIME_DIR`
    pub xdg: Option<&'a str>,
    pub is_dir: &'a dyn Fn(&Path) -> bool,
    /// The resolved path of something that exists (links followed), None when missing
    pub resolve: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// Owned by this user with mode 0700, as the XDG spec asks of a runtime folder
    pub private: &'a dyn Fn(&Path) -> bool,
}

impl Host<'_> {
    /// This machine. Runs the closure with it, since the host's values live only that long.
    pub(super) fn here<T>(with: impl FnOnce(&Host) -> T) -> T {
        let xdg = std::env::var("XDG_RUNTIME_DIR").ok();
        let host = Host { xdg: xdg.as_deref(), is_dir: &|p: &Path| p.is_dir(), resolve: &|p: &Path| std::fs::canonicalize(p).ok(), private: &owned_private };
        with(&host)
    }
}

/// Owned by the user this process runs as (the owner of `/proc/self`) with mode 0700
#[cfg(unix)]
fn owned_private(path: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let (Ok(folder), Ok(me)) = (std::fs::metadata(path), std::fs::metadata("/proc/self")) else { return false };
    folder.uid() == me.uid() && folder.permissions().mode() & 0o777 == 0o700
}

#[cfg(not(unix))]
fn owned_private(_: &Path) -> bool {
    false
}

/// bubblewrap arguments that hide the host session. Placed after the fresh `/tmp` and before the
/// policy's roots, so the workspace still has the last word on its own path.
pub(super) fn args(policy: &SandboxPolicy, host: &Host) -> Vec<String> {
    let mut out = Vec::new();
    for folder in runtime_masks(policy, host) {
        out.extend(["--tmpfs".to_string(), folder.to_string_lossy().into_owned()]);
    }
    for socket in socket_masks(host) {
        out.extend(["--ro-bind".to_string(), "/dev/null".to_string(), socket.to_string_lossy().into_owned()]);
    }
    for name in HOST_SESSION_VARS {
        out.extend(["--unsetenv".to_string(), name.to_string()]);
    }
    out
}

/// `/run/user` when it exists, and the host's `XDG_RUNTIME_DIR` when it is elsewhere and is
/// clearly a runtime folder. Only folders that exist: bubblewrap cannot make a mount point inside
/// the read-only root.
fn runtime_masks(policy: &SandboxPolicy, host: &Host) -> Vec<PathBuf> {
    let mut masks = Vec::new();
    let run_user = Path::new(RUN_USER);
    if (host.is_dir)(run_user) {
        masks.push(run_user.to_path_buf());
    }
    // Resolved first: `/var/run` is often a link to `/run`, and a mount point inside the
    // `/run/user` mask just made would not exist
    let Some(xdg) = host.xdg.filter(|x| x.starts_with('/')).map(|x| (host.resolve)(Path::new(x)).unwrap_or_else(|| PathBuf::from(x))) else {
        return masks;
    };
    // A wrong value (`/`, `/usr`, the home folder, a folder above the workspace) would hide what
    // the command needs: only a folder of this user's alone, above none of the bound paths
    // Roots compared as given and resolved: the XDG value is resolved, and a root may be spelled
    // through a link (Fedora Silverblue: `/home` is `/var/home`)
    let roots = std::iter::once(&policy.workspace).chain(&policy.read_roots).chain(&policy.write_roots);
    let covers_a_root = roots.into_iter().any(|root| root.starts_with(&xdg) || (host.resolve)(root).is_some_and(|real| real.starts_with(&xdg)));
    let elsewhere = xdg != Path::new("/") && !xdg.starts_with(run_user) && !xdg.starts_with("/tmp");
    if elsewhere && !covers_a_root && (host.is_dir)(&xdg) && (host.private)(&xdg) {
        masks.push(xdg);
    }
    masks
}

/// The container engine sockets that exist, resolved, each once. One inside `/run/user` is already
/// hidden with that folder.
fn socket_masks(host: &Host) -> Vec<PathBuf> {
    let mut sockets: Vec<PathBuf> = Vec::new();
    for socket in ENGINE_SOCKETS.iter().filter_map(|s| (host.resolve)(Path::new(s))) {
        if !socket.starts_with(RUN_USER) && !(host.is_dir)(&socket) && !sockets.contains(&socket) {
            sockets.push(socket);
        }
    }
    sockets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> SandboxPolicy {
        SandboxPolicy { workspace: PathBuf::from("/home/u/project"), read_roots: vec![PathBuf::from("/opt/pkg")], ..Default::default() }
    }

    /// A host with these folders and files; `/var/run` is a link to `/run`
    fn masks_on(xdg: Option<&str>, dirs: &[&str], files: &[&str], private: bool) -> Vec<String> {
        let is_dir = |p: &Path| dirs.iter().any(|d| Path::new(d) == p);
        let resolve = |p: &Path| {
            let real = PathBuf::from(p.to_string_lossy().replacen("/var/run/", "/run/", 1));
            (dirs.iter().chain(files).any(|d| Path::new(d) == real)).then_some(real)
        };
        let private = move |_: &Path| private;
        args(&policy(), &Host { xdg, is_dir: &is_dir, resolve: &resolve, private: &private })
    }

    fn mounts(args: &[String]) -> Vec<String> {
        args.windows(2).filter(|w| w[0] == "--tmpfs" || w[0] == "/dev/null").map(|w| w[1].clone()).collect()
    }

    #[test]
    fn the_runtime_folders_are_masked_and_the_session_variables_unset() {
        let args = masks_on(Some("/run/user/1000"), &["/run/user", "/run/user/1000"], &[], true);
        assert_eq!(mounts(&args), ["/run/user"]);
        for name in HOST_SESSION_VARS {
            assert!(args.windows(2).any(|w| w[0] == "--unsetenv" && w[1] == name), "{name}");
        }
        assert!(HOST_SESSION_VARS.contains(&"DISPLAY"));
        // A runtime folder elsewhere, of this user's alone: masked too
        assert_eq!(mounts(&masks_on(Some("/srv/run/1000"), &["/run/user", "/srv/run/1000"], &[], true)), ["/run/user", "/srv/run/1000"]);
        // Missing, or inside the sandbox's own /tmp: nothing more
        assert_eq!(mounts(&masks_on(Some("/tmp/xdg"), &["/run/user", "/tmp/xdg"], &[], true)), ["/run/user"]);
        assert!(mounts(&masks_on(None, &[], &[], true)).is_empty());
    }

    #[test]
    fn a_wrong_runtime_folder_value_is_never_masked() {
        let dirs = ["/", "/usr", "/home/u", "/opt", "/srv/shared"];
        // The root, a folder above the workspace or a read root
        for xdg in ["/", "/home/u", "/opt"] {
            assert!(mounts(&masks_on(Some(xdg), &dirs, &[], true)).is_empty(), "{xdg}");
        }
        // Not this user's alone (owner or mode)
        assert!(mounts(&masks_on(Some("/srv/shared"), &dirs, &[], false)).is_empty());
        assert!(mounts(&masks_on(Some("/usr"), &dirs, &[], false)).is_empty());
    }

    #[test]
    fn a_runtime_folder_above_a_root_spelled_through_a_link_is_not_masked() {
        // `/home` is a link to `/var/home`; the workspace is given as /home/u/run/project
        let resolve = |p: &Path| {
            let text = p.to_string_lossy();
            text.starts_with("/home/").then(|| PathBuf::from(format!("/var{text}"))).or_else(|| text.starts_with("/var/home/").then(|| p.to_path_buf()))
        };
        let policy = SandboxPolicy { workspace: PathBuf::from("/home/u/run/project"), ..Default::default() };
        let host = Host { xdg: Some("/home/u/run"), is_dir: &|_: &Path| true, resolve: &resolve, private: &|_: &Path| true };
        assert!(!mounts(&args(&policy, &host)).contains(&"/var/home/u/run".to_string()));
        // Not above the workspace: masked
        let other = SandboxPolicy { workspace: PathBuf::from("/home/u/project"), ..Default::default() };
        assert!(mounts(&args(&other, &host)).contains(&"/var/home/u/run".to_string()));
    }

    #[test]
    fn container_engine_sockets_are_covered_once_and_only_when_present() {
        // /var/run/docker.sock is /run/docker.sock: one mask
        let args = masks_on(None, &[], &["/run/docker.sock", "/run/podman/podman.sock"], true);
        assert_eq!(mounts(&args), ["/run/docker.sock", "/run/podman/podman.sock"]);
        assert!(args.windows(3).any(|w| w == ["--ro-bind", "/dev/null", "/run/docker.sock"]));
        assert!(mounts(&masks_on(None, &[], &[], true)).is_empty());
    }
}
