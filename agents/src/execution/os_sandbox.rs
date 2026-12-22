//! OS-level confinement of agent commands (plan: `.agent/plans/security/os-sandbox.md`).
//!
//! The allow / ask / deny policy (`policy.rs`) decides whether a command may run; this module decides
//! what the running process can touch. Linux uses bubblewrap: the whole filesystem read-only, a fresh
//! `/proc`, `/dev` and `/tmp`, `$HOME` and the Cluaiz home hidden, the workspace bound back writable, no
//! network unless allowed. The argument order follows Jan's `jail.rs` (`competitor-repos/jan@da44e32`):
//! masks first, then extra roots, then the workspace, so nothing later can shadow the one writable path.
//! macOS uses `sandbox-exec` with a profile holding the same rules; Windows uses an AppContainer
//! (`os_sandbox/appcontainer.rs`), started through a helper run of this binary.

pub mod appcontainer;
pub mod git;

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

/// `security.os_sandbox`: what to do with and without a backend
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SandboxMode {
    /// Confine when a backend exists; otherwise run unconfined and say so
    #[default]
    Auto,
    /// Refuse to run a command without a backend
    Required,
    /// Never confine (the behaviour before this module)
    Off,
}

/// The confinement tool found on this machine
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    Bubblewrap(PathBuf),
    /// macOS `sandbox-exec` with a generated profile
    Seatbelt,
    /// Windows AppContainer, through a helper run of this binary (its path)
    AppContainer(PathBuf),
    None,
}

impl Backend {
    pub fn name(&self) -> &'static str {
        match self {
            Backend::Bubblewrap(_) => "bubblewrap",
            Backend::Seatbelt => "seatbelt",
            Backend::AppContainer(_) => "appcontainer",
            Backend::None => "none",
        }
    }
}

/// bubblewrap is trusted only at fixed system paths, never through `PATH` (a planted `bwrap` earlier in
/// `PATH` would otherwise decide the confinement)
const BWRAP_PATHS: [&str; 2] = ["/usr/bin/bwrap", "/bin/bwrap"];

/// `sandbox-exec` is trusted only at its system path, as Jan does
const SEATBELT: &str = "/usr/bin/sandbox-exec";

/// The backend available here
pub fn detect() -> Backend {
    if cfg!(target_os = "linux") {
        for path in BWRAP_PATHS {
            if Path::new(path).is_file() && bwrap_works(Path::new(path)) {
                return Backend::Bubblewrap(PathBuf::from(path));
            }
        }
    }
    if cfg!(target_os = "macos") && Path::new(SEATBELT).is_file() {
        return Backend::Seatbelt;
    }
    if cfg!(windows) && appcontainer::available() {
        if let Ok(exe) = std::env::current_exe() {
            return Backend::AppContainer(exe);
        }
    }
    Backend::None
}

/// Whether bubblewrap can create its namespaces here. The binary can be installed where it cannot
/// run: WSL1, containers without user namespaces, kernels with unprivileged user namespaces turned off
/// (sysctl or AppArmor). Found but not working would make every confined command fail, so it counts
/// as no backend: auto runs unconfined with the warning, required refuses. The probe uses the same
/// namespace flags as a real command (`bwrap_args`).
fn bwrap_works(bwrap: &Path) -> bool {
    std::process::Command::new(bwrap)
        .args(["--ro-bind", "/", "/", "--proc", "/proc", "--dev", "/dev", "--unshare-net", "--unshare-pid", "--die-with-parent", "--", "/bin/sh", "-c", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The backend of this machine, probed once per process
fn backend_here() -> &'static Backend {
    static BACKEND: std::sync::OnceLock<Backend> = std::sync::OnceLock::new();
    BACKEND.get_or_init(detect)
}

/// What the confined command may touch
#[derive(Debug, Clone, Default)]
pub struct SandboxPolicy {
    /// The one writable folder (the command's working folder)
    pub workspace: PathBuf,
    /// Hidden behind an empty tmpfs: `$HOME`, the Cluaiz home
    pub hidden: Vec<PathBuf>,
    /// Bound back read-only after the masks (for example a package cache under `$HOME`)
    pub read_roots: Vec<PathBuf>,
    /// Bound back writable after the masks
    pub write_roots: Vec<PathBuf>,
    pub allow_network: bool,
    /// Read-only inside the workspace: git hooks and config, which git runs outside the sandbox later
    /// (`git::guard`)
    pub read_only: Vec<PathBuf>,
    /// The workspace's `.git` folder: writable inside, but it may not be moved or removed
    pub git_dir: Option<PathBuf>,
}

/// The program and arguments to spawn, and which backend confines them
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confined {
    pub program: String,
    pub args: Vec<String>,
    pub backend: &'static str,
}

/// Wraps `program args` for `backend` under `mode`. Without a backend: `Auto` and `Off` return the
/// command unchanged with backend "none", `Required` refuses.
pub fn confine(program: &str, args: &[String], policy: &SandboxPolicy, mode: SandboxMode, backend: &Backend) -> Result<Confined> {
    let plain = || Confined { program: program.to_string(), args: args.to_vec(), backend: "none" };
    if mode == SandboxMode::Off {
        return Ok(plain());
    }
    let unconfined = |reason: &str| -> Result<Confined> {
        if mode == SandboxMode::Required {
            bail!("security.os_sandbox is required, but this command cannot be OS-confined: {reason}");
        }
        Ok(plain())
    };
    // A workspace that is the Cluaiz home or holds it binds the home back writable, after its mask:
    // `session.token` and the config with provider keys would be open to the command
    if exposes_engine_home(&policy.workspace, cluaiz_home().as_deref()) {
        return unconfined(ENGINE_HOME_WORKSPACE);
    }
    match backend {
        Backend::Bubblewrap(bwrap) => {
            let mut wrapped = bwrap_args(policy);
            wrapped.push("--".into());
            wrapped.push(program.to_string());
            wrapped.extend(args.iter().cloned());
            Ok(Confined { program: bwrap.to_string_lossy().into_owned(), args: wrapped, backend: backend.name() })
        }
        Backend::Seatbelt => {
            // The home folder is unreadable, so git stopped on `~/.gitconfig` ("Operation not
            // permitted", GitHub macos-15 runner, 2026-11-22). bubblewrap's empty home has no global
            // git config; the same here: git reads none
            let mut wrapped = vec!["-p".to_string(), seatbelt_profile(policy), "/usr/bin/env".into(), "GIT_CONFIG_GLOBAL=/dev/null".into()];
            wrapped.push(program.to_string());
            wrapped.extend(args.iter().cloned());
            Ok(Confined { program: SEATBELT.to_string(), args: wrapped, backend: backend.name() })
        }
        // An AppContainer grant on the home folder (or a folder above it) would rewrite the ACL of every
        // file under it, and expose all of it: refuse such a workspace instead of confining it
        // Measured on a Windows 11 dev machine (2026-11-20): Node.js from its installer (its folder does
        // not grant app containers access) and Python under AppData do not start in a container. Auto
        // must not break them, so on Windows only `required` confines
        Backend::AppContainer(_) if mode == SandboxMode::Auto => Ok(plain()),
        Backend::AppContainer(_) if covers_home(policy) => unconfined("on Windows the workspace must be a project folder, not your home folder or a folder above it"),
        Backend::AppContainer(exe) => {
            let wrapped = appcontainer::helper_args(policy, program, args);
            Ok(Confined { program: exe.to_string_lossy().into_owned(), args: wrapped, backend: backend.name() })
        }
        Backend::None => unconfined(NO_BACKEND),
    }
}

/// A Seatbelt profile with the same rules as the bubblewrap arguments. In a profile the later rule
/// wins, so the order matches bubblewrap's: everything readable, writes only to the workspace, write
/// roots and temp, hidden paths unreadable, read roots and the workspace readable again.
fn seatbelt_profile(policy: &SandboxPolicy) -> String {
    // Seatbelt matches the resolved path: `/var/folders/..` is `/private/var/folders/..`, `/tmp` is
    // `/private/tmp`. A rule on the spelled path alone never matched there, so the deny on `.git/hooks`
    // of a workspace under the temp folder let writes through (GitHub macos-15 runner, 2026-11-22).
    // Every rule names both spellings.
    let spellings = |path: &Path| -> Vec<String> {
        let mut out = vec![path.to_string_lossy().into_owned()];
        if let Ok(real) = std::fs::canonicalize(path) {
            let real = real.to_string_lossy().into_owned();
            if !out.contains(&real) {
                out.push(real);
            }
        }
        out.into_iter().map(|p| p.replace('\\', "\\\\").replace('"', "\\\"")).collect()
    };
    let q = |path: &Path| spellings(path).iter().map(|p| format!("(subpath \"{p}\")")).collect::<Vec<_>>().join(" ");
    let mut writable = vec![q(&policy.workspace), "(subpath \"/private/tmp\")".into(), "(subpath \"/private/var/folders\")".into(), "(subpath \"/dev\")".into()];
    writable.extend(policy.write_roots.iter().map(|r| q(r)));
    let mut profile = String::from("(version 1)
(allow default)
(deny file-write* (subpath \"/\"))
");
    profile += &format!("(allow file-write* {})
", writable.join(" "));
    if !policy.hidden.is_empty() {
        let hidden: Vec<String> = policy.hidden.iter().map(|h| q(h)).collect();
        profile += &format!("(deny file-read* file-write* {})
", hidden.join(" "));
    }
    let back: Vec<String> = policy.read_roots.iter().chain(&policy.write_roots).map(|r| q(r)).chain([q(&policy.workspace)]).collect();
    profile += &format!("(allow file-read* {})
", back.join(" "));
    let writable_back: Vec<String> = policy.write_roots.iter().map(|r| q(r)).chain([q(&policy.workspace)]).collect();
    profile += &format!("(allow file-write* {})
", writable_back.join(" "));
    // Git hooks and config stay read-only, and the `.git` folder's own entry cannot be renamed or removed
    let lit = |path: &Path| spellings(path).iter().map(|p| format!("(literal \"{p}\")")).collect::<Vec<_>>().join(" ");
    let locked: Vec<String> = policy.read_only.iter().map(|p| q(p)).chain(policy.git_dir.iter().map(|d| lit(d))).collect();
    if !locked.is_empty() {
        profile += &format!("(deny file-write* {})
", locked.join(" "));
    }
    // A workspace that contains a hidden path (an agent started in `$HOME`) has just reopened it: deny
    // it once more, as the bubblewrap arguments mask it again
    let again: Vec<String> = reopened(policy).into_iter().map(|h| q(h)).collect();
    if !again.is_empty() {
        profile += &format!("(deny file-read* file-write* {})
", again.join(" "));
    }
    if !policy.allow_network {
        profile += "(deny network*)
(allow network* (local unix-socket))
";
    }
    profile
}

/// The runtime folder (sockets) inside bubblewrap's private `/tmp`
const SANDBOX_RUNTIME_DIR: &str = "/tmp/runtime";

/// Variables that point a program at the host session's sockets (the session bus with its secret
/// service, the Wayland display, the SSH agent). Unset inside bubblewrap only; an unconfined
/// command keeps them.
const HOST_SESSION_VARS: [&str; 3] = ["DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "SSH_AUTH_SOCK"];

/// The host's runtime folders to hide: `/run/user` (every user's `/run/user/<uid>`: the session
/// bus, `gnupg/S.gpg-agent`, the keyring's SSH socket) and the host's `XDG_RUNTIME_DIR` when it
/// is elsewhere. A read-only bind does not stop `connect()` on a socket, so they must be masked.
/// Only folders that exist: bubblewrap cannot make a mount point inside the read-only root.
fn host_runtime_masks(host_xdg: Option<&str>, is_dir: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut masks = Vec::new();
    let run_user = Path::new("/run/user");
    if is_dir(run_user) {
        masks.push(run_user.to_path_buf());
    }
    // Resolved first: `/var/run` is often a link to `/run`, and a mount point inside the `/run/user`
    // mask just made would not exist
    let resolved = host_xdg.filter(|x| x.starts_with('/')).map(|x| std::fs::canonicalize(x).unwrap_or_else(|_| PathBuf::from(x)));
    if let Some(xdg) = resolved.filter(|p| !p.starts_with(run_user) && !p.starts_with("/tmp")) {
        if is_dir(&xdg) {
            masks.push(xdg);
        }
    }
    masks
}

/// bubblewrap arguments, in the order that keeps the workspace the last word on its own path
fn bwrap_args(policy: &SandboxPolicy) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    let p = |path: &Path| path.to_string_lossy().into_owned();

    push(&["--ro-bind", "/", "/"]);
    // `XDG_RUNTIME_DIR` is where a program keeps its sockets (XDG Base Directory spec). The host's
    // `/run/user/<uid>` is read-only in here, so a server that makes a socket there stopped at
    // start (`agent-browser`: "Failed to create socket directory: Read-only file system", Run 164).
    // A folder in the sandbox's own `/tmp` takes its place
    push(&[
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
        "--setenv", "TMPDIR", "/tmp",
        "--setenv", "npm_config_cache", "/tmp/.npm",
        "--setenv", "npm_config_logs_dir", "/tmp/.npm-logs",
        "--dir", SANDBOX_RUNTIME_DIR,
        "--setenv", "XDG_RUNTIME_DIR", SANDBOX_RUNTIME_DIR,
    ]);
    let host_xdg = std::env::var("XDG_RUNTIME_DIR").ok();
    for runtime in host_runtime_masks(host_xdg.as_deref(), &|p: &Path| p.is_dir()) {
        push(&["--tmpfs", &p(&runtime)]);
    }
    for name in HOST_SESSION_VARS {
        push(&["--unsetenv", name]);
    }
    for hide in policy.hidden.iter().filter(|h| !inside_other(h, &policy.hidden)) {
        push(&mask(hide).iter().map(String::as_str).collect::<Vec<_>>());
    }
    for root in &policy.read_roots {
        if !policy.write_roots.contains(root) {
            push(&["--ro-bind", &p(root), &p(root)]);
        }
    }
    for root in &policy.write_roots {
        push(&["--bind", &p(root), &p(root)]);
    }
    let ws = p(&policy.workspace);
    push(&["--bind", &ws, &ws, "--chdir", &ws]);
    // `.git` bound onto itself becomes a mount point, which cannot be renamed or removed; then its hooks
    // and config come back read-only
    if let Some(dir) = &policy.git_dir {
        push(&["--bind", &p(dir), &p(dir)]);
    }
    for path in &policy.read_only {
        push(&["--ro-bind", &p(path), &p(path)]);
    }
    // A hidden path inside a root that was just bound back (`.ssh` when the workspace is `$HOME`,
    // `credentials.toml` inside `~/.cargo`) is visible again: mask it once more
    for hide in reopened(policy) {
        push(&mask(hide).iter().map(String::as_str).collect::<Vec<_>>());
    }
    if !policy.allow_network {
        push(&["--unshare-net"]);
    }
    push(&["--unshare-pid", "--die-with-parent", "--new-session"]);
    a
}

/// Hidden paths that sit strictly inside a root the policy binds back (workspace, read or write
/// roots): every backend hides them again after the roots
fn reopened(policy: &SandboxPolicy) -> Vec<&PathBuf> {
    let roots: Vec<&PathBuf> = std::iter::once(&policy.workspace).chain(&policy.read_roots).chain(&policy.write_roots).collect();
    policy.hidden.iter().filter(|h| roots.iter().any(|r| h != r && h.starts_with(r))).collect()
}

/// Inside another hidden path, so already hidden by that one's mask (and a bubblewrap mount point
/// inside an empty tmpfs may not exist)
fn inside_other(path: &Path, hidden: &[PathBuf]) -> bool {
    hidden.iter().any(|other| other != path && path.starts_with(other))
}

/// bubblewrap arguments that hide one path: an empty tmpfs over a folder, `/dev/null` over a file
fn mask(path: &Path) -> Vec<String> {
    let shown = path.to_string_lossy().into_owned();
    if path.is_file() { vec!["--ro-bind".into(), "/dev/null".into(), shown] } else { vec!["--tmpfs".into(), shown] }
}

/// The mode in force: `CLUAIZ_OS_SANDBOX` for one run, else `os_sandbox` in permission.json (default
/// auto). Read on every command, so a changed setting applies to the next command without a restart.
pub fn current_mode() -> SandboxMode {
    let from_env = std::env::var("CLUAIZ_OS_SANDBOX").ok().filter(|v| !v.trim().is_empty());
    parse_mode(&from_env.unwrap_or_else(|| cluaiz_security::PermissionSchema::load().os_sandbox))
}

/// One of `cluaiz_security::OS_SANDBOX_MODES`. Anything else is `Required`: a value the user typed
/// wrong (`requierd`) must not quietly turn confinement down, and the refusal names the setting.
fn parse_mode(value: &str) -> SandboxMode {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => SandboxMode::Auto,
        "off" => SandboxMode::Off,
        _ => SandboxMode::Required,
    }
}

/// Folders under `$HOME` that hold credentials; hidden from every confined process
const SECRET_DIRS: [&str; 5] = [".ssh", ".gnupg", ".aws", ".config/gh", ".docker"];

/// Credential files inside folders that come back as toolchain roots (crates.io token)
const SECRET_FILES: [&str; 2] = [".cargo/credentials.toml", ".cargo/credentials"];

/// Folders a toolchain under `$HOME` needs besides the one on `PATH`: rustup's `cargo` in
/// `~/.cargo/bin` runs the toolchains kept in `~/.rustup`
const TOOLCHAIN_COMPANIONS: [(&str, &str); 1] = [(".cargo", ".rustup")];

/// Read roots for the toolchains on `PATH` that live under `$HOME` (rustup, nvm, pyenv, bun, go,
/// `~/.local/bin`): each `PATH` entry's top folder under `$HOME` (only the entry itself for `.local`,
/// whose `share` holds keyrings), never a secret folder, the Cluaiz home or `$HOME` itself. Without
/// them a confined agent command finds no `cargo`, `node` or `python` installed per user (plan,
/// risks). Read-only: a download into `~/.cargo/registry` still fails, as in any read-only toolchain.
fn toolchain_roots(home: &Path, path_var: &std::ffi::OsStr, cluaiz_home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for entry in std::env::split_paths(path_var) {
        let Ok(inside) = entry.strip_prefix(home) else { continue };
        let Some(top) = inside.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()) else { continue };
        if SECRET_DIRS.iter().any(|d| d.split('/').next() == Some(top.as_str())) {
            continue;
        }
        let root = if top == ".local" { entry.clone() } else { home.join(&top) };
        if cluaiz_home.is_some_and(|c| root.starts_with(c) || c.starts_with(&root)) {
            continue;
        }
        let companions = TOOLCHAIN_COMPANIONS.iter().filter(|(t, _)| *t == top).map(|(_, c)| home.join(c));
        for candidate in std::iter::once(root).chain(companions) {
            if !roots.contains(&candidate) {
                roots.push(candidate);
            }
        }
    }
    roots
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// Why there is no backend, per platform
const NO_BACKEND: &str = if cfg!(target_os = "linux") {
    "bubblewrap not found at /usr/bin/bwrap or /bin/bwrap, or it cannot create namespaces here (WSL1, a container, or unprivileged user namespaces turned off; Ubuntu 23.10 and later need an AppArmor profile for /usr/bin/bwrap, see docs/engine/permission.md)"
} else if cfg!(target_os = "macos") {
    "/usr/bin/sandbox-exec not found"
} else if cfg!(windows) {
    "AppContainer is not available (Windows 8 or later is needed)"
} else {
    "no OS sandbox exists for this platform"
};

/// Why a workspace at or above the Cluaiz home is never confined
const ENGINE_HOME_WORKSPACE: &str = "the workspace is the Cluaiz home or a folder above it, which would expose its session token and config; open a project folder instead";

/// Whether `workspace` is the Cluaiz home or a folder above it. Folders that exist are compared
/// resolved, so another spelling of the same folder (letter case on Windows, `..`, a link) still counts.
fn exposes_engine_home(workspace: &Path, engine_home: Option<&Path>) -> bool {
    let Some(engine_home) = engine_home else { return false };
    resolved_home_path(engine_home).starts_with(resolved_home_path(workspace))
}

/// Compare missing children in the same canonical namespace as their existing ancestors.
fn resolved_home_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().map(|dir| dir.join(path)).unwrap_or_else(|_| path.to_path_buf()) };
    for ancestor in absolute.ancestors() {
        if let Ok(mut resolved) = std::fs::canonicalize(ancestor) {
            let Ok(tail) = absolute.strip_prefix(ancestor) else { return absolute };
            for component in tail.components() {
                match component {
                    std::path::Component::ParentDir => { resolved.pop(); }
                    std::path::Component::CurDir => {}
                    _ => resolved.push(component.as_os_str()),
                }
                if let Ok(real) = std::fs::canonicalize(&resolved) { resolved = real; }
            }
            return resolved;
        }
    }
    absolute
}

/// Why auto mode left commands unconfined with this backend and policy
fn unconfined_reason(backend: &Backend, policy: &SandboxPolicy) -> &'static str {
    if exposes_engine_home(&policy.workspace, cluaiz_home().as_deref()) {
        return ENGINE_HOME_WORKSPACE;
    }
    match backend {
        Backend::None => NO_BACKEND,
        Backend::AppContainer(_) => WINDOWS_AUTO,
        _ => "the workspace is the home folder or above it",
    }
}

const WINDOWS_AUTO: &str = "on Windows auto mode does not confine, because tools such as Node.js and a per-user Python cannot start inside an AppContainer; confine with `cluaiz permission os-sandbox required`";

/// Whether a granted root is the home folder or contains it
fn covers_home(policy: &SandboxPolicy) -> bool {
    let Some(home) = home() else { return false };
    std::iter::once(&policy.workspace).chain(&policy.read_roots).chain(&policy.write_roots).any(|root| home.starts_with(root))
}

/// The Cluaiz home (models, config with provider keys, tool packages)
fn cluaiz_home() -> Option<PathBuf> {
    std::env::var_os("CLUAIZ_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".cluaiz")))
}

/// What every confined process loses: the secret folders and files under `$HOME`, and the Cluaiz home.
/// Only those that exist: bubblewrap mounts a mask on each, and a mount point it would have to create
/// inside a read-only root fails the whole command (run 28: `Can't mkdir ~/.cargo/credentials`); a path
/// that does not exist holds nothing to hide.
fn secrets() -> Vec<PathBuf> {
    let mut hidden: Vec<PathBuf> = home().into_iter().flat_map(|h| SECRET_DIRS.iter().chain(&SECRET_FILES).map(move |d| h.join(d))).collect();
    hidden.extend(cluaiz_home());
    hidden.retain(|path| path.exists());
    hidden
}

impl SandboxPolicy {
    /// An agent command: the whole `$HOME` hidden (its secret folders masked again if the workspace is
    /// `$HOME`), the Cluaiz home hidden, the workspace writable. Network stays allowed until the execution
    /// policy has a network permission (plan, step 3 note).
    pub fn for_agent(workspace: &Path) -> Self {
        let mut hidden: Vec<PathBuf> = home().into_iter().collect();
        hidden.extend(secrets());
        // Toolchains under `$HOME` come back read-only on Linux and macOS. Not on Windows: there a read
        // root is an ACL grant written on the user's folders, and auto mode does not confine anyway.
        // Only roots that exist: a `PATH` entry may name a missing folder (the GitHub Ubuntu runner has
        // `~/.local/bin` on `PATH` but no such folder), and bubblewrap fails the whole command when a
        // bind source is missing (`Can't find source path`), as with the secret masks above
        let read_roots = match (cfg!(unix), home(), std::env::var_os("PATH")) {
            (true, Some(home), Some(path)) => toolchain_roots(&home, &path, cluaiz_home().as_deref()).into_iter().filter(|r| r.exists()).collect(),
            _ => Vec::new(),
        };
        let git = git::guard(workspace);
        Self { workspace: workspace.to_path_buf(), hidden, read_roots, allow_network: true, read_only: git.read_only, git_dir: git.dir, ..Default::default() }
    }

    /// A tool's own process (MCP server, native plugin): `$HOME` stays readable for language caches
    /// (npm, uv), its secret folders and the Cluaiz home are hidden, the tool's package folder is
    /// bound back read-only, the workspace is writable, network as the tool's permission says.
    pub fn for_tool(workspace: &Path, package: &Path, allow_network: bool) -> Self {
        let hidden = secrets();
        let git = git::guard(workspace);
        Self { workspace: workspace.to_path_buf(), hidden, read_roots: vec![package.to_path_buf()], allow_network, read_only: git.read_only, git_dir: git.dir, ..Default::default() }
    }
}

/// One line for users: whether agent commands are OS-confined here, and how
pub fn status_line() -> String {
    let backend = backend_here();
    match (current_mode(), &backend) {
        (SandboxMode::Off, _) => "OS sandbox: off (os_sandbox = off); only the approval policy applies.".into(),
        (_, Backend::None) => format!("OS sandbox: not available here ({NO_BACKEND}); only the approval policy applies."),
        (SandboxMode::Auto, Backend::AppContainer(_)) => format!("OS sandbox: available (AppContainer) but off: {WINDOWS_AUTO}."),
        (_, backend) => format!("OS sandbox: on ({}); commands see the workspace, not your home folder or Cluaiz's files.", backend.name()),
    }
}

/// Whether a tool's own process may use the network: its declared `network` permission and the user's
/// choice (`permissions.rs`). A tool that declares no network permission keeps the network for now, so
/// existing packages that download at start (`npx`, `uvx`) keep working; this tightens once every
/// registry package declares it.
pub fn tool_network(config_dir: &Path, tool_type: &str, id: &str, package: &Path) -> bool {
    let manifest = std::fs::read_to_string(package.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .unwrap_or_default();
    let declared = crate::permissions::effective(config_dir, tool_type, id, &manifest);
    declared.iter().find(|p| p.kind == "network").is_none_or(|p| p.on)
}

/// Confines `program args` under `policy` with the mode and backend of this machine. Says once per
/// process when commands run unconfined in auto mode.
pub fn confine_here(program: &str, args: &[String], policy: &SandboxPolicy) -> Result<Confined> {
    static NOTICE: std::sync::Once = std::sync::Once::new();
    let backend = backend_here();
    let mode = current_mode();
    let confined = confine(program, args, policy, mode, backend)?;
    if mode == SandboxMode::Auto && confined.backend == "none" {
        let reason = unconfined_reason(backend, policy);
        if reason == ENGINE_HOME_WORKSPACE {
            // Said on every command: it is a setup to change, not a fact of this machine
            tracing::warn!("This command is not OS-confined ({reason}); the allow/ask/deny policy still applies");
        } else {
            NOTICE.call_once(|| tracing::warn!("Commands are not OS-confined here ({reason}); the allow/ask/deny policy still applies"));
        }
    }
    Ok(confined)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> SandboxPolicy {
        SandboxPolicy {
            workspace: PathBuf::from("/home/u/project"),
            hidden: vec![PathBuf::from("/home/u"), PathBuf::from("/home/u/.cluaiz")],
            read_roots: vec![PathBuf::from("/home/u/.cargo")],
            write_roots: vec![],
            allow_network: false,
            ..Default::default()
        }
    }

    fn bwrap() -> Backend {
        Backend::Bubblewrap(PathBuf::from("/usr/bin/bwrap"))
    }

    fn pos(args: &[String], seq: &[&str]) -> usize {
        args.windows(seq.len())
            .position(|w| w.iter().zip(seq).all(|(a, b)| a == b))
            .unwrap_or_else(|| panic!("{seq:?} not in {args:?}"))
    }

    #[test]
    fn bubblewrap_hides_home_and_binds_the_workspace_last() {
        let c = confine("sh", &["-c".into(), "ls".into()], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        assert_eq!(c.program, "/usr/bin/bwrap");
        assert_eq!(c.backend, "bubblewrap");
        let a = &c.args;
        assert_eq!(&a[..3], ["--ro-bind", "/", "/"]);
        let home = pos(a, &["--tmpfs", "/home/u"]);
        let cargo = pos(a, &["--ro-bind", "/home/u/.cargo", "/home/u/.cargo"]);
        let ws = pos(a, &["--bind", "/home/u/project", "/home/u/project"]);
        assert!(home < cargo && cargo < ws, "masks, then read roots, then the workspace");
        // the command itself comes after `--`, unchanged
        let sep = a.iter().position(|x| x == "--").unwrap();
        assert_eq!(&a[sep + 1..], ["sh", "-c", "ls"]);
        assert!(ws < sep);
    }

    #[test]
    fn network_is_cut_unless_allowed() {
        let off = confine("curl", &[], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        assert!(off.args.contains(&"--unshare-net".to_string()));
        let mut allowed = policy();
        allowed.allow_network = true;
        let on = confine("curl", &[], &allowed, SandboxMode::Auto, &bwrap()).unwrap();
        assert!(!on.args.contains(&"--unshare-net".to_string()));
    }

    #[test]
    fn a_root_that_is_also_writable_is_bound_once_writable() {
        let mut p = policy();
        p.write_roots = vec![PathBuf::from("/home/u/.cargo")];
        let c = confine("cargo", &[], &p, SandboxMode::Auto, &bwrap()).unwrap();
        assert!(!c.args.windows(2).any(|w| w[0] == "--ro-bind" && w[1] == "/home/u/.cargo"));
        pos(&c.args, &["--bind", "/home/u/.cargo", "/home/u/.cargo"]);
    }

    #[test]
    fn without_a_backend_auto_runs_plain_and_required_refuses() {
        let args = vec!["-c".to_string(), "ls".to_string()];
        let auto = confine("sh", &args, &policy(), SandboxMode::Auto, &Backend::None).unwrap();
        assert_eq!((auto.program.as_str(), auto.args.clone(), auto.backend), ("sh", args.clone(), "none"));
        assert!(confine("sh", &args, &policy(), SandboxMode::Required, &Backend::None).is_err());
    }

    #[test]
    fn a_workspace_at_home_masks_the_secret_folders_again() {
        let mut p = policy();
        p.workspace = PathBuf::from("/home/u");
        p.hidden.push(PathBuf::from("/home/u/.ssh"));
        let c = confine("sh", &[], &p, SandboxMode::Auto, &bwrap()).unwrap();
        let ws = pos(&c.args, &["--bind", "/home/u", "/home/u"]);
        let last_ssh = c.args.windows(2).rposition(|w| w[0] == "--tmpfs" && w[1] == "/home/u/.ssh").unwrap();
        assert!(last_ssh > ws, "the secret folder is masked after the workspace bind");
    }

    #[test]
    fn seatbelt_profile_hides_home_and_keeps_the_workspace() {
        let c = confine("sh", &["-c".into(), "ls".into()], &policy(), SandboxMode::Auto, &Backend::Seatbelt).unwrap();
        assert_eq!((c.program.as_str(), c.backend), ("/usr/bin/sandbox-exec", "seatbelt"));
        assert_eq!(c.args[0], "-p");
        let profile = &c.args[1];
        let deny = profile.find("(deny file-read* file-write* (subpath \"/home/u\")").unwrap();
        let back = profile.rfind("(allow file-read* (subpath \"/home/u/.cargo\")").unwrap();
        assert!(deny < back, "read roots come back after the home is hidden");
        assert!(profile.contains("(deny network*)"));
        assert_eq!(&c.args[2..], ["/usr/bin/env", "GIT_CONFIG_GLOBAL=/dev/null", "sh", "-c", "ls"]);
    }

    #[test]
    fn seatbelt_reopens_a_home_workspace_but_not_its_secrets() {
        let mut p = policy();
        p.workspace = PathBuf::from("/home/u");
        p.hidden.push(PathBuf::from("/home/u/.ssh"));
        let profile = seatbelt_profile(&p);
        let reopen = profile.rfind("(allow file-write* (subpath \"/home/u\")").unwrap();
        let ssh = profile.rfind("(subpath \"/home/u/.ssh\")").unwrap();
        assert!(profile[..ssh].rfind("(deny file-read* file-write*").unwrap() > reopen);
        assert!(reopen < ssh, "the workspace is usable and .ssh is denied after it");
    }

    #[test]
    fn appcontainer_reruns_this_binary_as_the_helper() {
        let exe = Backend::AppContainer(PathBuf::from("C:/bin/cluaiz.exe"));
        assert_eq!(confine("cmd.exe", &[], &policy(), SandboxMode::Auto, &exe).unwrap().backend, "none", "auto does not confine on Windows");
        let c = confine("cmd.exe", &["/c".into(), "dir".into()], &policy(), SandboxMode::Required, &exe).unwrap();
        assert_eq!((c.program.as_str(), c.backend), ("C:/bin/cluaiz.exe", "appcontainer"));
        assert_eq!(c.args[0], appcontainer::HELPER_FLAG);
        assert_eq!(&c.args[c.args.len() - 3..], ["cmd.exe", "/c", "dir"]);
    }

    #[test]
    fn appcontainer_refuses_the_home_folder_as_workspace() {
        let Some(home) = home() else { return };
        let mut p = policy();
        p.workspace = home;
        let exe = Backend::AppContainer(PathBuf::from("cluaiz.exe"));
        assert!(confine("cmd.exe", &[], &p, SandboxMode::Required, &exe).is_err());
        assert_eq!(confine("cmd.exe", &[], &p, SandboxMode::Auto, &exe).unwrap().backend, "none");
    }

    #[test]
    fn a_mistyped_mode_confines_instead_of_turning_confinement_down() {
        assert_eq!(parse_mode("auto"), SandboxMode::Auto);
        assert_eq!(parse_mode(" OFF "), SandboxMode::Off);
        assert_eq!(parse_mode("required"), SandboxMode::Required);
        assert_eq!(parse_mode("requierd"), SandboxMode::Required);
    }

    #[test]
    fn toolchains_on_path_under_home_come_back_but_secrets_do_not() {
        let home = Path::new("/home/u");
        let path = std::env::join_paths([
            "/usr/bin", "/home/u/.cargo/bin", "/home/u/.nvm/versions/node/v22/bin", "/home/u/.local/bin",
            "/home/u/.ssh/bin", "/home/u/.cluaiz/bin", "/home/u", "/home/u/.cargo/bin",
        ]).unwrap();
        let roots = toolchain_roots(home, &path, Some(Path::new("/home/u/.cluaiz")));
        let want: Vec<PathBuf> = ["/home/u/.cargo", "/home/u/.rustup", "/home/u/.nvm", "/home/u/.local/bin"].iter().map(PathBuf::from).collect();
        assert_eq!(roots, want);
    }

    #[test]
    fn a_secret_inside_a_read_root_is_masked_after_the_root() {
        let mut p = policy();
        p.hidden.push(PathBuf::from("/home/u/.cargo/credentials.toml"));
        let c = confine("sh", &[], &p, SandboxMode::Auto, &bwrap()).unwrap();
        let cargo = pos(&c.args, &["--ro-bind", "/home/u/.cargo", "/home/u/.cargo"]);
        let cred = c.args.iter().rposition(|x| x == "/home/u/.cargo/credentials.toml").unwrap();
        assert!(cred > cargo, "the credentials are hidden after ~/.cargo comes back");
        let profile = confine("sh", &[], &p, SandboxMode::Auto, &Backend::Seatbelt).unwrap().args[1].clone();
        let back = profile.rfind("(allow file-read* (subpath \"/home/u/.cargo\")").unwrap();
        let deny = profile.rfind("/home/u/.cargo/credentials.toml").unwrap();
        assert!(deny > back);
    }

    #[test]
    fn a_workspace_at_or_above_the_engine_home_runs_plain_in_auto_and_is_refused_in_required() -> anyhow::Result<()> {
        if !crate::memory::test_home::run("execution::os_sandbox::tests::a_workspace_at_or_above_the_engine_home_runs_plain_in_auto_and_is_refused_in_required")? { return Ok(()); }
        let engine = Path::new("/home/u/.cluaiz");
        assert!(exposes_engine_home(engine, Some(engine)), "the Cluaiz home itself");
        assert!(exposes_engine_home(Path::new("/home/u"), Some(engine)), "a folder above it");
        assert!(!exposes_engine_home(Path::new("/home/u/.cluaiz/workspace"), Some(engine)), "its own workspace folder inside it");
        assert!(!exposes_engine_home(Path::new("/home/u/project"), Some(engine)));
        assert!(!exposes_engine_home(engine, None));

        let Some(engine) = cluaiz_home() else { return Ok(()) };
        for workspace in [engine.clone(), engine.parent().map(Path::to_path_buf).unwrap_or_else(|| engine.clone())] {
            let mut p = policy();
            p.workspace = workspace;
            for backend in [bwrap(), Backend::Seatbelt, Backend::AppContainer(PathBuf::from("cluaiz.exe"))] {
                let auto = confine("sh", &[], &p, SandboxMode::Auto, &backend).unwrap();
                assert_eq!((auto.program.as_str(), auto.backend), ("sh", "none"), "{}", backend.name());
                let refused = confine("sh", &[], &p, SandboxMode::Required, &backend).err().map(|e| e.to_string()).unwrap_or_default();
                assert!(refused.contains(ENGINE_HOME_WORKSPACE), "{}: {refused}", backend.name());
            }
        }
        Ok(())
    }

    #[test]
    fn an_absent_engine_home_is_still_inside_its_existing_parent() {
        let root = std::env::temp_dir().join(format!("cluaiz-home-resolution-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let engine = root.join("engine-not-created");
        let before = exposes_engine_home(&root, Some(&engine));
        println!("before creation: engine_exists={}, parent_exists={}, contains={before}", engine.exists(), root.exists());
        println!("resolved engine={:?}; resolved parent={:?}", engine.canonicalize().unwrap_or_else(|_| engine.clone()), root.canonicalize().unwrap());
        std::fs::create_dir_all(&engine).unwrap();
        let after = exposes_engine_home(&root, Some(&engine));
        println!("after creation: engine_exists={}, parent_exists={}, contains={after}", engine.exists(), root.exists());
        std::fs::remove_dir_all(root).unwrap();
        assert!(before && after, "containment must not depend on whether the Engine home has been created");
    }

    fn git_policy() -> SandboxPolicy {
        let mut p = policy();
        p.git_dir = Some(PathBuf::from("/home/u/project/.git"));
        p.read_only = vec![PathBuf::from("/home/u/project/.git/hooks"), PathBuf::from("/home/u/project/.git/config")];
        p
    }

    #[test]
    fn bubblewrap_keeps_git_hooks_and_config_read_only_after_the_workspace() {
        let c = confine("sh", &[], &git_policy(), SandboxMode::Auto, &bwrap()).unwrap();
        let ws = pos(&c.args, &["--bind", "/home/u/project", "/home/u/project"]);
        let dir = pos(&c.args, &["--bind", "/home/u/project/.git", "/home/u/project/.git"]);
        let hooks = pos(&c.args, &["--ro-bind", "/home/u/project/.git/hooks", "/home/u/project/.git/hooks"]);
        let config = pos(&c.args, &["--ro-bind", "/home/u/project/.git/config", "/home/u/project/.git/config"]);
        assert!(ws < dir && dir < hooks && hooks < config, "after the workspace bind, so it cannot shadow them");
        let plain = confine("sh", &[], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        assert!(!plain.args.iter().any(|a| a.contains(".git")), "no repository, no binds");
    }

    #[test]
    fn seatbelt_denies_writes_to_git_hooks_and_config_after_the_workspace() {
        let profile = seatbelt_profile(&git_policy());
        let allow = profile.rfind("(allow file-write* (subpath \"/home/u/project\")").unwrap();
        let deny = profile.find("(deny file-write* (subpath \"/home/u/project/.git/hooks\") (subpath \"/home/u/project/.git/config\") (literal \"/home/u/project/.git\"))").unwrap();
        assert!(deny > allow, "the later rule wins in a profile");
    }

    #[test]
    fn seatbelt_rules_name_the_resolved_path_too() {
        // Seatbelt matches resolved paths; a workspace reached through a link (macOS `/var` is
        // `/private/var`) needs its rules under the real path as well
        let real = std::env::temp_dir().join(format!("cluaiz-sbx-real-{}", std::process::id()));
        std::fs::create_dir_all(real.join(".git/hooks")).unwrap();
        let resolved = std::fs::canonicalize(&real).unwrap();
        let mut p = git_policy();
        p.workspace = real.clone();
        p.read_only = vec![real.join(".git/hooks")];
        p.git_dir = Some(real.join(".git"));
        let profile = seatbelt_profile(&p);
        let hooks = resolved.join(".git").join("hooks").to_string_lossy().replace('\\', "\\\\");
        assert!(profile.contains(&format!("(subpath \"{hooks}\")")), "{profile}");
        let _ = std::fs::remove_dir_all(&real);
    }

    #[test]
    fn off_never_wraps_even_with_a_backend() {
        let c = confine("sh", &[], &policy(), SandboxMode::Off, &bwrap()).unwrap();
        assert_eq!((c.program.as_str(), c.backend), ("sh", "none"));
    }

    #[test]
    fn bubblewrap_routes_temp_and_npm_cache_inside_sandbox_tmp() {
        let c = confine("npx", &[], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        let tmp = pos(&c.args, &["--tmpfs", "/tmp"]);
        let tmpdir = pos(&c.args, &["--setenv", "TMPDIR", "/tmp"]);
        let cache = pos(&c.args, &["--setenv", "npm_config_cache", "/tmp/.npm"]);
        let logs = pos(&c.args, &["--setenv", "npm_config_logs_dir", "/tmp/.npm-logs"]);
        assert!(tmp < tmpdir && tmp < cache && tmp < logs);
    }

    #[test]
    fn the_host_runtime_folders_are_masked_and_session_variables_unset() {
        let dirs = ["/run/user", "/var/run/user/1000"];
        let is_dir = |p: &Path| dirs.iter().any(|d| Path::new(d) == p);
        assert_eq!(host_runtime_masks(Some("/run/user/1000"), &is_dir), vec![PathBuf::from("/run/user")]);
        assert_eq!(host_runtime_masks(Some("/var/run/user/1000"), &is_dir), vec![PathBuf::from("/run/user"), PathBuf::from("/var/run/user/1000")]);
        // Inside the sandbox's own /tmp, or missing: nothing more to mask
        assert_eq!(host_runtime_masks(Some("/tmp/xdg"), &|_| true), vec![PathBuf::from("/run/user")]);
        assert!(host_runtime_masks(None, &|_| false).is_empty());
        let c = confine("npx", &[], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        let program = pos(&c.args, &["--", "npx"]);
        for name in HOST_SESSION_VARS {
            assert!(pos(&c.args, &["--unsetenv", name]) < program);
        }
    }

    #[test]
    fn bubblewrap_gives_a_writable_runtime_folder_for_sockets() {
        let c = confine("npx", &[], &policy(), SandboxMode::Auto, &bwrap()).unwrap();
        let tmp = pos(&c.args, &["--tmpfs", "/tmp"]);
        let made = pos(&c.args, &["--dir", "/tmp/runtime"]);
        let set = pos(&c.args, &["--setenv", "XDG_RUNTIME_DIR", "/tmp/runtime"]);
        // The folder is made inside the fresh /tmp, before the program starts
        assert!(tmp < made && made < set && set < pos(&c.args, &["--", "npx"]));
    }
}
