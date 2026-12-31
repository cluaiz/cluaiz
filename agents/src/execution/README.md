<!-- name: agents/src/execution
description: Running programs for the agent and tools: the command safety check, timeouts and process-tree kill, PTY, skill scripts and each program's environment. -->

# Running commands and tool programs (`agents/src/execution/`)

Running programs on the host for the agent and for tools: the safety check of a command line before it runs
(`ExecutionPolicy`), the process itself with timeout, cancel, output limits and killing the whole process tree
(`SandboxTerminalRunner`), an interactive terminal for commands that ask questions (`pty_runner.rs`), a
skill's script in its declared language (`DeclarativeScriptRunner`), and the environment each program gets
(`EnvironmentResolver`). The terminal agent's `run_command`, the API chat's command tool, skills' scripts, MCP
servers and `system.exec` run through here.

## At a glance

- **Platform Support:** Windows (PowerShell, `cmd.exe` when the line starts with it, ConPTY,
  a job object), Linux and macOS (`sh -c`, a pty, `kill -9 -<pgid>`).
- **Reusability Level:** Internal execution backend of `cluaiz-agents`, used by `cmd` and `api`.
- **Note on the name:** "Sandbox" means checked and limited, not isolated: a command runs with
  the user's rights. Only WebAssembly plugins are closed in (`plugins/`).

## How a command runs

```mermaid
flowchart LR
    CALLER["Caller<br/>run_command · skill script · MCP server · system.exec"]
    POLICY["policy.rs · ExecutionPolicy::evaluate<br/>policy_rules.rs"]
    DEC{"PolicyDecision"}
    ENV["environment.rs<br/>resolve (scrub secrets) · for_tool (cleared)"]
    RUN["terminal_runner.rs<br/>SandboxTerminalRunner"]
    PTY["pty_runner.rs<br/>interactive"]
    SCRIPT["script_runner.rs<br/>DeclarativeScriptRunner"]
    PROC["OS process<br/>PowerShell / cmd / sh"]
    RES["result.rs<br/>TerminalRunResult (capped output, exit meaning)"]

    CALLER --> POLICY --> DEC
    DEC -->|"Deny"| RES
    DEC -->|"AskConfirmation"| CALLER
    DEC -->|"Allow"| RUN
    SCRIPT --> RUN
    CALLER -->|"interactive"| PTY --> PROC
    ENV --> RUN
    RUN --> PROC --> RES
```

## Interface

- **`policy.rs`:** `ExecutionPolicy::evaluate(command, cwd, SecurityMode) -> PolicyDecision`
  (`Allow`, `AskConfirmation { reason, command }`, `Deny { reason }`); `chains(command)`.
- **`policy_rules.rs`:** `HARD_DENIED_PATTERNS`, `SENSITIVE_SYSTEM_PATHS`,
  `READ_ONLY_COMMAND_PREFIXES` (Windows, Linux, macOS).
- **`terminal_runner.rs`:** `SandboxTerminalRunner::{validate_command, execute, execute_direct,
  execute_advanced, execute_with_env, execute_streaming}`, `StdinMode`, `CancelHandle`.
- **`pty_runner.rs`:** `execute_interactive`.
- **`script_runner.rs`:** `ExecutionManifest`, `LanguageConfig`,
  `DeclarativeScriptRunner::{execute, execute_with_tool_dir, resolve_language_config}`.
- **`environment.rs`:** `EnvironmentResolver::{resolve, for_tool}`, `ResolvedEnvironment`.
- **`result.rs`:** `TerminalRunResult`, `truncate_output`, `explain_exit_code`,
  `DEFAULT_MAX_STDOUT_BYTES` (50 KiB), `DEFAULT_MAX_STDERR_BYTES` (20 KiB).
- **Export Type:** Public Rust API of `cluaiz-agents`.
- **Dependencies:** `tokio` (process, time, watch), `portable-pty` (ConPTY / pty),
  `cluaiz_agents::registry::SecurityMode`.

## Files

- `policy.rs`:
  - **Logic:** In order: (1) a hard-denied destructive pattern anywhere in the line → `Deny`, in
    every mode; (2) a working folder that does not exist → `Deny`; (3) by `SecurityMode`:
    - `Inherit`: a sensitive system or credential path → `Deny`; a recursive delete
      (`rm -rf`, `rmdir /s`, `rd /s`, `Remove-Item -Recurse`) → `AskConfirmation`; else `Allow`.
    - `RequireApproval`: a read-only start (`ls`, `git status`, …) that does not chain → `Allow`;
      anything else → `AskConfirmation`.
    - `AlwaysAllow` → `Allow` (the hard denials still applied in step 1).
  - **Why:** `chains` catches `;`, `|`, `&`, redirects, backticks, `$(` and new lines: a
    read-only start says nothing about the rest of the line.
- `policy_rules.rs`: the three lists, as data.
- `terminal_runner.rs`:
  - **Logic:** Picks the shell (PowerShell `-NoProfile -NonInteractive`, or `cmd.exe /c` when the
    line starts with `cmd`, `sh -c` elsewhere), starts the process with the resolved environment,
    reads stdout and stderr line by line on their own threads (non-UTF-8 console bytes become
    replacement characters), optionally streams each line to a callback.
  - **Flow:** Ends on exit, on timeout (180 s by default) or on cancel; then `Tree::end` ends the
    command and everything it started (on Windows its job object, `../job.rs`; `kill -9 -<pgid>` elsewhere). Output that a
    background child keeps open is read for at most 2 s more (`OUTPUT_GRACE`).
  - **Why:** Killing only the shell leaves its children running; tokio's child pipes ended the
    whole program on Windows, so pipes are read on plain threads.
- `pty_runner.rs`: a command in a real terminal (ConPTY / pty) whose keyboard is the user's, for
  installers and prompts that ask questions. Only for a command the user typed or one the model
  marks as interactive.
- `script_runner.rs`: runs a skill's script from its `package.json` `execution` block: the
  language's command template and file extension, a scratch folder in the working folder, taken away after the call
  when the call made it and it is empty. The function that was called is written into the
  arguments as `_fn`; a `_fn` in the arguments themselves is overwritten.
- `environment.rs`:
  - **Logic:** `resolve` inherits the host environment, drops secrets when asked (names like
    `OPENAI_API_KEY`, `AWS_SECRET_ACCESS_KEY`, `GITHUB_TOKEN`, or containing `API_KEY`,
    `SECRET`, `TOKEN`, `PASSWORD`) and puts a virtualenv first on `PATH`. `for_tool` starts from
    an empty environment: only the system basics a program needs plus the tool's own values (see
    [docs/engine/tools.md](../../../docs/engine/tools.md)).
- `os_sandbox.rs`: `confine` / `confine_here` turn a program and its arguments into the confined
  ones for this platform; `SandboxPolicy::for_agent` / `for_tool` say what a process may touch;
  `current_mode` reads `os_sandbox` (or `CLUAIZ_OS_SANDBOX`); `status_line` for `/permissions`. See the
  section "OS sandbox" below.
- `os_sandbox/appcontainer.rs`: the Windows backend: helper arguments, the helper's own parsing, ACL
  grants and the `CreateProcessW` spawn inside the AppContainer.
- `result.rs`: the run's result with stdout capped at 50 KiB and stderr at 20 KiB: the first and
  the last half are kept, the middle is cut, on character boundaries; and a sentence for
  well-known exit codes and for a cancel.

## Failure and recovery

- **Destructive command:** denied before anything runs, in every mode, also with `--yes`.
- **Needs confirmation without a person to ask** (piped stdin, no approval channel): the caller
  refuses it.
- **Timeout or cancel:** the whole process tree is killed; the result says it was cancelled or
  timed out, with the output so far.
- **Background child holding the pipe:** the answer returns after the 2 s grace instead of
  waiting for it.
- **Huge output:** capped; the start and the end are kept, the middle is cut.
- **Missing working folder:** denied with the path.

## OS sandbox (`os_sandbox.rs`, 2026-11-20)

![Approval policy first, then the OS sandbox: the command sees the project folder, not the home folder or secrets](../../../docs/assets/engine/two-walls.png)

Every process this crate starts for an agent or a tool goes through `os_sandbox::confine_here`: agent
commands (`terminal_runner.rs` direct and shell, `pty_runner.rs`), MCP servers (`mcp/client.rs`) and native
plugins (`plugins/executor.rs`). Plan and reasons: `.agent/plans/security/os-sandbox.md`.

| Platform | Backend | What a confined process gets |
|---|---|---|
| Linux | bubblewrap at `/usr/bin/bwrap` or `/bin/bwrap` (never through `PATH`), used only when a probe run with the same namespace flags succeeds (WSL1, containers and kernels without unprivileged user namespaces count as no backend) | whole filesystem read-only; fresh `/proc`, `/dev`, `/tmp` (`TMPDIR`, npm's cache and logs, and `XDG_RUNTIME_DIR` = `/tmp/runtime` point into it, so a server can make its socket there: `agent-browser` stopped with "Failed to create socket directory: Read-only file system" in Run 164 because `/run/user/<uid>` is read-only inside); the host session hidden (`os_sandbox/session.rs`): `/run/user` behind an empty tmpfs, and the host's own `XDG_RUNTIME_DIR` too when it is elsewhere, not `/`, above none of the bound paths, and owned by this user with mode 0700 (so a wrong value such as `/usr` or the home folder is never masked); the Docker and Podman sockets (`/run/docker.sock`, `/var/run/docker.sock`, `/run/podman/podman.sock`, resolved, when present) covered with `/dev/null`, since a user in the `docker` group gets host root through them; `DBUS_SESSION_BUS_ADDRESS`, `WAYLAND_DISPLAY`, `DISPLAY` and `SSH_AUTH_SOCK` unset (`HOST_SESSION_VARS`). A read-only bind does not stop `connect()` on a socket, so before this a confined tool could reach the session bus (secret service), `gnupg/S.gpg-agent`, the keyring's SSH socket and the Docker API by path although `~/.gnupg` and `~/.ssh` were hidden. An unconfined command keeps these variables; agent: `$HOME` and the Cluaiz home hidden, the toolchains on `PATH` under `$HOME` back read-only (`~/.cargo` with `~/.rustup`, `~/.nvm`, `~/.pyenv`, `~/.local/bin`, ...); tool: `$HOME` secret folders (`.ssh`, `.gnupg`, `.aws`, `.config/gh`, `.docker`), cargo's credential files and the Cluaiz home hidden, its package folder read-only; a secret inside any root that comes back is hidden again after it, and so is the folder of the artifacts (`.artifact`) when the workspace is the default one; the workspace writable (secret folders masked again when the workspace is `$HOME`), except its git hooks and config, read-only, and its `.git` folder bound onto itself so it cannot be moved or removed; own PID namespace; no network unless allowed |
| macOS | `/usr/bin/sandbox-exec` with a generated profile, the command run through `/usr/bin/env GIT_CONFIG_GLOBAL=/dev/null` | the same rules as a Seatbelt profile; git hooks and config get `(deny file-write*)` after the workspace's allow, and the `.git` entry itself a literal deny, so it cannot be renamed. Every rule names the path as given and as resolved, because Seatbelt matches the resolved path (`/var/folders` is `/private/var/folders`). git reads no global config: the home is unreadable and git stopped on `~/.gitconfig`, while bubblewrap's empty home simply has none |
| Windows | AppContainer (`os_sandbox/appcontainer.rs`), one container per workspace | only what an ACL grants the container: the workspace (full access, except its git hooks and config: read and execute) and the read roots; Windows and Program Files stay readable (Windows grants them to all app containers); the user's home is not readable; no network unless allowed, and never `localhost` |

How the Windows backend starts a command: an AppContainer is a token attribute passed to `CreateProcessW`,
and `std`, `tokio` and `portable-pty` commands cannot pass it. So `confine` returns this binary with
`--cluaiz-os-sandbox-exec <policy> -- <command>`; `cmd/src/main.rs` calls `run_helper_if_requested` first,
which grants the ACLs, starts the command in the container with its own std handles (the caller's pipes or
terminal pass through), waits, and exits with the command's code (126 when the setup itself fails). The
helper sits in a kill-on-close job, so killing it on a timeout also ends the command. Jan does the same
(`competitor-repos/jan@da44e32`, `tauri-plugin-agent-tools/src/tools/appcontainer.rs`); Codex's
restricted-token backend with sandbox users and firewall rules was not taken, because our policy is a few
roots and one network switch. Only a binary that called `run_helper_if_requested` gets this backend, so a
test binary never re-runs itself.

Decisions: an ACE is written only when the folder does not already have it, because applying an
inheritable ACE walks the whole tree (seconds on a project with `target/`); a workspace that is the home
folder or above it is not confined (auto runs it unconfined with the warning, required refuses), because
granting it would rewrite the ACL of every file in the profile; a secret folder inside a granted root (`.ssh` when
the workspace is the home folder) stops inheriting the grant and gets no access for the container
(`limit`, below; a deny ACE did not hide it).

Git hooks and config stay read-only (`os_sandbox/git.rs`, reported by a Reddit user on 2026-11-22). A
confined command may write the project, so without this it could put a script in `.git/hooks` or set
`core.hooksPath` / `core.fsmonitor` in `.git/config`; the user's next `git commit`, outside the sandbox,
would run it unconfined. `git::guard` lists, when the policy is made (per agent command; once when an MCP
server starts): `<ws>/.git/hooks` and `<ws>/.git/config`; for a `.git` file (worktree, submodule) the file
itself and the hooks and config of its `gitdir:` and that folder's `commondir`. Only paths that exist
(a missing bind source fails bubblewrap, runs 28 and 41) and that sit inside the workspace (anything
outside is not writable anyway). The `.git` folder itself cannot be swapped for a new one with its own
hooks: bubblewrap binds it onto itself (a mount point cannot be renamed), Seatbelt denies writes to its
literal path. On Windows a deny ACE was the first try and did not work: with the container's explicit deny
on `.git/hooks`, a write through the inherited workspace grant still succeeded (2026-11-22, Windows 11;
the same held for the deny ACE on a secret folder inside the workspace: the container could read and
write it). So `limit` stops the path inheriting: its inherited ACEs are copied as its own, the
container's are dropped, and the container gets read and execute (git paths) or nothing (secrets). Measured on this Windows 11 machine with the built
helper and a fresh `git init`: writes to `.git/hooks/pre-commit`, a `.sample` hook and `.git/config`, `del
.git\config` and `move .git .git-old` all exit 1; reading the config, writing `file.txt` and
`.git/description2` exit 0; the host user can still write the hooks; a second run gives the same result. With a `.ssh` folder inside
the workspace passed as hidden: reading a file in it, listing it and writing into it all exit 1, while
the host user still reads it.

A workspace that is the Cluaiz home or a folder above it is never confined, on every backend: auto runs
the command unconfined with a warning on every such command, required refuses (`exposes_engine_home`).
The reason: the workspace is bound back writable after the masks, so it reopens the Cluaiz home, and the
re-mask of hidden paths (`reopened`) only covers paths strictly inside a root. When the workspace is the
Cluaiz home itself (`h == r`), `session.token` and the config with provider keys stayed open. Both paths
are compared resolved, so another spelling of the same folder counts. The Engine's own default workspace,
`<Cluaiz home>/workspace` (`EnvironmentManager::default_workspace_dir`), sits inside the home and is
confined as usual: it comes back writable and the rest of the Cluaiz home stays hidden.

Mode: `os_sandbox` in permission.json (`cluaiz permission os-sandbox <mode>`, CEP `config.set` section
`engine`), or `CLUAIZ_OS_SANDBOX` for one run; read on every command. A value that is not one of the three
counts as `required`, so a typo never turns confinement down. `auto` (default: confine when a backend exists, else run and warn once),
`required` (refuse without a backend), `off`. Network: agent commands keep it until the execution policy has a
network permission; a tool loses it only when its declared `network` permission is off (`tool_network`).
`/permissions` and `/strict` in the terminal agent print the state (`status_line`).

On Windows, auto mode does not confine: in run 27 Node.js (its installer's folder does not grant app
containers access) and a Python installed under AppData did not start inside a container, so confining by
default would break common agent commands. `os_sandbox = required` confines. Inside a container
PowerShell's progress bar cannot read the console; `$ProgressPreference='SilentlyContinue'` avoids it.

Tested: argument and profile unit tests (`cargo test -p cluaiz-agents --lib os_sandbox`, 26 pass on 2026-11-22, Windows 11, including `a_workspace_at_or_above_the_engine_home_runs_plain_in_auto_and_is_refused_in_required` and the git checks). `agents/tests/os_sandbox_real.rs` has `git_hooks_are_read_only` (hooks, config, swapping `.git`, the rest writable); it is ignored by default and was not run yet on Linux or macOS. Windows
on a real machine: `test/cloud/runs/2026-11-20-run27-windows-os-sandbox/` (home, `.ssh`, `.cluaiz` and
Documents denied, workspace writable, network only when allowed, exit codes pass through). Linux on a real
machine: `test/cloud/runs/2026-11-21-run28-linux-os-sandbox/` (Ubuntu 24.04: 8 / 8 checks after the AppArmor
profile; stock 24.04 blocks bubblewrap and the probe falls back). macOS and Ubuntu on GitHub runners:
`.github/workflows/os-sandbox.yml`. Its first run (2026-11-22, run 44973794679): `macos-15` 9 / 9 checks
and 19 unit tests pass (sandbox-exec, with cargo, node and python3); `ubuntu-24.04` failed every
command with `bwrap: Can't find source path /home/runner/.local/bin`: that folder is on the runner's
`PATH` but does not exist, and a missing bind source fails bubblewrap. `for_agent` now keeps only the
toolchain roots that exist (same rule as the secret masks). Second run with that fix (run 44975252052):
9 / 9 checks and 19 unit tests on both `macos-15` and `ubuntu-24.04`. Logs and table: `test/cloud/runs/2026-11-22-run41-os-sandbox-github-ci/`.
With `git_hooks_are_read_only` added (run 45007317477, after giving each real check its own folder:
the two tests had shared one and removed it under each other): `ubuntu-24.04` 2 / 2 tests and every
check pass; on `macos-15` the git checks failed: a write to `.git/hooks` went through, because the
workspace sat under `/var/folders` and the deny named that spelling while Seatbelt matched
`/private/var/folders`, and `git add` stopped on the unreadable `~/.gitconfig`. Both fixed above (both
spellings in every rule, no global git config); `seatbelt_rules_name_the_resolved_path_too` checks the
first, 27 unit tests pass on Windows 11. The macOS rerun is the proof still to come.

## Decisions

| Decision | Why (evidence) | Alternative not taken |
|---|---|---|
| A read-only start (`ls`, `git status`) runs without approval only when the line does not chain | `chains` catches `;`, `\|`, `&`, redirects, backticks, `$(` and new lines: a read-only start says nothing about the rest of the line | trust the first word |
| A call can be stopped without handing a signal through every function (`until_stopped`, a task-local value) | the chat calls a tool by its name, and only some tools start a program | a cancel argument in `execute_tool_by_name` and all it calls |
| Timeout and cancel end the whole process tree (a job object on Windows, `kill -9 -<pgid>` elsewhere) | killing only the shell leaves its children running. The job knows every process of the command, also one whose parent has ended | kill the shell only. `taskkill /T /F` alone: it follows the ids of the parents, so it left a program whose parent had ended, and an id given out again can lead to a stranger. It is still used when Windows refuses the job |
| The job of a command does not end with its handle, the one of an MCP server does | a finished command may leave a program running on purpose (`a_program_left_in_the_background_does_not_hold_the_answer`) | one kind of job for both |
| stdout and stderr are read on plain threads | tokio's child pipes ended the whole program on Windows | tokio pipes |
| Windows confinement: an AppContainer helper, as Jan does | our policy is a few roots and one network switch | Codex's restricted-token backend with sandbox users and firewall rules |
| An ACL entry is written only when the folder does not have it yet | an inheritable entry walks the whole tree (seconds on a project with `target/`) | write it every time |
| A workspace that is the home folder or above it is not confined (auto warns, required refuses) | granting it would rewrite the ACL of every file in the profile | confine it anyway |
| Output capped at 50 KiB stdout and 20 KiB stderr, start and end kept | a huge output must not fill the model's context | keep everything, or only the start |

## Tested

49 unit tests in this folder. Part of `cargo test -p cluaiz-agents`: 161 passed, 1 ignored on 2026-11-21 (Windows 11).

| Area | Tests |
|---|---|
| Approval policy (`policy.rs`) | `test_hard_denied_destructive_commands_all_os`, `test_cross_platform_sensitive_paths_blocked_in_sandbox`, `test_non_existent_cwd_denied`, `test_strict_mode_confirmation_and_read_only_allowed`, `test_sandboxed_safe_commands_allowed`, `a_read_only_start_does_not_cover_a_chained_line`, `test_dangerous_command_blocked` |
| Environment | `test_secret_scrubbing`, `a_tool_gets_only_the_system_basics_and_its_own_values`, `test_venv_path_injection`, `test_clean_shell_and_stdin` |
| Terminal runner and PTY | `terminal_output_becomes_plain_lines`, `a_command_asks_and_the_keyboard_answers`, `stopping_and_the_timeout_end_a_waiting_command`, `a_timeout_also_ends_what_the_command_started`, `a_stop_ends_every_process_of_its_command_and_no_other` (Windows, `test_stop_tree.rs`), `a_program_left_in_the_background_does_not_hold_the_answer`, `output_that_is_not_utf8_is_kept`, `test_truncate_small_output`, `test_truncate_large_output`, `test_signal_explanation`, `test_sandbox_runner_basic_echo`, `test_streaming_sends_each_line_while_keeping_the_output`, `test_cancel_handle` |
| OS sandbox (all backends, built as text on every OS) | `bubblewrap_hides_home_and_binds_the_workspace_last`, `network_is_cut_unless_allowed`, `a_root_that_is_also_writable_is_bound_once_writable`, `without_a_backend_auto_runs_plain_and_required_refuses`, `a_workspace_at_home_masks_the_secret_folders_again`, `seatbelt_profile_hides_home_and_keeps_the_workspace`, `seatbelt_reopens_a_home_workspace_but_not_its_secrets`, `appcontainer_reruns_this_binary_as_the_helper`, `appcontainer_refuses_the_home_folder_as_workspace`, `a_mistyped_mode_confines_instead_of_turning_confinement_down`, `toolchains_on_path_under_home_come_back_but_secrets_do_not`, `a_secret_inside_a_read_root_is_masked_after_the_root`, `a_workspace_at_or_above_the_engine_home_runs_plain_in_auto_and_is_refused_in_required`, `bubblewrap_keeps_git_hooks_and_config_read_only_after_the_workspace`, `seatbelt_denies_writes_to_git_hooks_and_config_after_the_workspace`, `off_never_wraps_even_with_a_backend`, `bubblewrap_routes_temp_and_npm_cache_inside_sandbox_tmp`, `bubblewrap_gives_a_writable_runtime_folder_for_sockets`, `the_session_masks_come_after_tmp_and_before_the_workspace`, `the_runtime_folders_are_masked_and_the_session_variables_unset`, `a_wrong_runtime_folder_value_is_never_masked`, `container_engine_sockets_are_covered_once_and_only_when_present`, `a_runtime_folder_above_a_root_spelled_through_a_link_is_not_masked`, `git_hooks_and_config_reach_the_helper_as_read_only`, `a_repository_keeps_its_hooks_and_config_and_its_git_folder_in_place`, `a_git_file_guards_itself_and_the_folders_it_names_inside_the_workspace`, `no_repository_guards_nothing`, `secrets_inside_a_granted_root_are_denied`, `one_container_per_workspace`, `quoting_follows_the_c_runtime_rules`, `cmd_gets_its_command_in_its_own_form`, `helper_args_round_trip`, `a_normal_launch_is_not_a_helper_run` |

Real machines: `agents/tests/os_sandbox_real.rs` (ignored by default) passed on Windows (run 27) and
Linux (run 28, 8 of 8 checks); see `test/cloud/runs/`. macOS on a GitHub `macos-15` runner: 9 of 9
(`.github/workflows/os-sandbox.yml`, 2026-11-22).

The Engine-home containment guard resolves a missing path through an existing
ancestor, so a raw missing Windows path is compared in the same canonical form
as its parent. The regression covers the path before and after creation; the
ambient-home guard test runs in its own process. No parallel home mutator was
identified; missing-home normalization reproduced the failure without one.

The process-tree timeout regression keeps a deadline of 5 seconds and the original
before-output and under 15-second assertions, plus a child-exit check. On Windows
it starts a hidden child lasting 60 seconds with .NET and flushes console output, avoiding
the fixture's Start-Process cmdlet dependency. Its isolated home and backend
assertion ensure host-visible PIDs. No runtime timeout or sandbox default changes.

Run128 passed three whole-crate release rounds: 287 library and 11 integration
tests per round, zero failures, six pre-existing ignored tests and no doctest
examples. Setup, diagnostics and limits are in the [sandbox benchmark](../../../test/benchmarks/os-sandbox.md).

On Windows a stop is checked with real processes (Windows cloud machine, 2026-12-25): `cmd` with a child and a
grandchild, PowerShell with the same, and a child whose parent has already ended. Each refused a polite `taskkill`
without `/F` first. With the job object all are gone, and the stopped call returned after 2 to 7 ms. Before, with
`taskkill /T /F`, the third one ran on and the call returned after 4.1 s. A command that nobody stopped, its child, and
a program that a finished command had left running went on in every case:
`cargo test -p cluaiz-agents --lib -- stop_tree --nocapture`.

On Linux the runner starts a separate process group. On timeout or cancellation it passes
the negative group ID after the option delimiter to kill. A failed termination command now
logs its status or launch error. The runner still attempts to stop the direct child and waits for it.
The group signal does not reach a process that has left the group.

Run 137 at 8ebe2623 reported a sleeping child in both agents logs. Neither log recorded
the old kill command status. Check the argument test and a_timeout_also_ends_what_the_command_started
on Linux before closing the issue. The latter must still print before, return in under
15 seconds and leave no running child.

## Pending

| Item | Why it is open |
|---|---|
| A real run on macOS | Linux done in run 28; the same test runs on a Mac: `cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture` |
| Runtime folder and session masks checked only as arguments | `os_sandbox_real.rs` checks on Linux that `XDG_RUNTIME_DIR` is writable, that the session variables are unset and that the host's runtime folder is empty inside; `mcp:browser` must open a page under `bwrap`. All wait for a Linux VM run. A program that needs the host session (desktop bus, audio, Wayland, the SSH agent) does not get it inside, by design |
| `/tmp/runtime` is mode 0755, not the 0700 the XDG spec asks for | `--perms 0700` needs bubblewrap 0.5 or later and the probe does not check the version, so an older bubblewrap would fail every command; inside the sandbox's own `/tmp` and PID namespace no other user's process sees it |
| A workspace, read or write root that is `/tmp` or contains it | its later `--bind` covers the fresh `/tmp`: `/tmp/runtime` is gone (a program can still create it, the folder is writable) and `TMPDIR` and npm's cache land in the host's `/tmp` |
| The system bus stays reachable | `/run/dbus/system_bus_socket` is not masked: many programs and libraries expect it, and what a caller may do there is limited by polkit and the bus policy, not by this sandbox |
| A host `XDG_RUNTIME_DIR` under `/tmp` with a `/tmp` root | the runtime folder is not masked when it is under `/tmp` (the fresh `/tmp` hides it); a workspace or root that is `/tmp` binds the host's `/tmp` back, and its sockets with it |
| A root that contains `/run` (a workspace at `/`) | its later `--bind` brings `/run/user` and the container sockets back; such a workspace already shares the whole system |
| `DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` unset is no barrier while the network is allowed | the variables are only a pointer: with the shared network namespace the abstract X11 (`@/tmp/.X11-unix/X0`) and D-Bus sockets can still be reached by a program that knows their names (see the abstract socket row) |
| Other container sockets are not masked | only `/run/docker.sock`, `/var/run/docker.sock` and `/run/podman/podman.sock`; a custom `DOCKER_HOST` path and `/run/containerd/containerd.sock` stay reachable |
| Abstract unix sockets stay reachable when the network is allowed | the session bus can listen on an abstract address (`unix:abstract=...`) and X11 on `@/tmp/.X11-unix/X0`; those are reached through the network namespace, which is shared when `allow_network` is on. The bus address variable is unset, but a program that knows the name can still connect |
| macOS: Seatbelt leaves the session sockets reachable | the profile is `(allow default)` with writes denied: connecting to a unix socket is allowed (including `SSH_AUTH_SOCK` under `/private/tmp/com.apple.launchd.*`), and Mach services such as the keychain's are not limited. `XDG_RUNTIME_DIR` is usually unset there, so `agent-browser` would use `~/.agent-browser`, which Seatbelt keeps read-only. Not changed: limiting sockets and Mach lookups needs a profile tested on a Mac |
| Ubuntu 23.10+ blocks bubblewrap by default (AppArmor) | Run 28: the probe falls back to unconfined; the user needs the AppArmor profile in run 28's SUMMARY. A notice that names it, or an installer step, is not built |
| Agent commands keep the network | No network permission for agent commands yet; cutting it would break `npm install` and `cargo build` |
| Windows: a program that asks to leave the job, or that starts before the command is in it, runs on after a stop | the job lets a program leave it (`JOB_OBJECT_LIMIT_BREAKAWAY_OK`), as a process on Linux can leave its group; the command joins its job right after its start. Neither case is tested |
| Windows: agent and MCP through `required` end to end | Run 27 called the helper directly; the agent and MCP paths are covered by unit tests only |
| Toolchain read roots measured on Linux and macOS (does `cargo build`, `npm test`, `python` run confined?) | Derived from `PATH` (`toolchain_roots`), unit-tested only; read-only, so a download into `~/.cargo/registry` or `~/.npm` fails |
| Windows: per-user toolchains (Python under AppData) in `required` mode | Not given back: a read root on Windows is an ACL grant on the user's own folders |
