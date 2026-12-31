<!-- name: Security and authentication
description: How the Engine protects tool runs, files and the API: auth, API keys, approvals, OS sandbox, locally and on a server. -->

# Security & Authentication Architecture

> **Document Type:** System Architecture & Security Reference  
> **Status:** Active & Implemented  
> **Component:** `cluaiz_api`, `engines`, `engine_core`

---

## 1. Executive Summary & Threat Model

Cluaiz is an AI engine that runs models and an agent runtime. Because the engine executes tools, reads/writes files, and can run in both local desktop environments and cloud/server deployments, it enforces a defense-in-depth security model:

1. **Local Threat Model:** Protect developer laptops against browser drive-by attacks, malicious web scripts attempting cross-origin requests, and untrusted agent file escapes.
2. **Server/Cloud Threat Model:** Protect multi-tenant, remote, or LAN deployments with Bearer token authentication (`Authorization: Bearer sk-cluaiz-...`) instead of hardcoded URL or origin lists.
3. **Two walls around a command:** the approval policy (workspace checks and human approval) decides whether a command runs; the OS sandbox (`os_sandbox` in `permission.json`) decides what the running process can touch. With `auto` (the default) agent commands, MCP servers and native plugins are confined on Linux (bubblewrap) and macOS (sandbox-exec): they see the project folder and the system, not your home folder, `~/.ssh`, `~/.aws` or Cluaiz's own files. Windows is not confined in `auto`; `required` confines on every platform or refuses to run. WebAssembly plugins run inside the Engine with no file or program access and with instruction and memory limits. Details: [permission.json](../engine/permission.md#approvals-and-the-os-sandbox).

![The agent wants to run a command; the approval policy decides whether it runs, then the OS sandbox decides what it can touch](../assets/engine/two-walls.png)

```mermaid
flowchart TD
    Client["Client / App / Agent"] -->|HTTP request| Preflight{"OPTIONS?"}
    Preflight -->|Yes| CORS["CORS layer"]
    Preflight -->|No| Required{"api_auth.required?
(owner's setting)"}
    Required -->|No| Pass["Request runs"]
    Required -->|Yes| Valid{"Valid Bearer token?"}
    Valid -->|Yes| Pass
    Valid -->|No| Health{"/health?"}
    Health -->|Yes| Pass
    Health -->|No| Block["401 Unauthorized"]
    Pass --> Route{"Route"}
    Route -->|"/v1/cep, /mcp"| Cep["CEP: scope check, path check
(cep::roots + Call::check_path), approvals"]
    Route -->|"standard routes"| Std["Chat, models, embeddings, audio handlers"]
```

---

## 2. Bearer Token Authentication Architecture

### 2.1 Dual-Token Authentication System

The engine accepts two types of cryptographic Bearer tokens via the standard `Authorization: Bearer <token>` HTTP header:

1. **User / Server API Keys (`sk-cluaiz-...`):**
   * Configured in `permission.json` under `api_auth.tokens`, each with a name (`{ "name", "token" }`).
   * Each key saves the id of the user it signs in, made once with the user and not from the key's name; several keys may name one user. The user's sessions, organisations and sharing are the user's own, and owner-only methods (keys, approvals, storage rules, the user list) are refused. The session token and requests while authentication is off are the owner.
   * Created with `cluaiz token`, or in the App's Settings.
   * Used by external scripts, remote web apps, SDKs, and cURL clients.
2. **Local Session Token (`session.token`):**
   * Generated dynamically on engine boot (`auth::initialize_session_token`).
   * Stored in `~/.cluaiz/session.token` with restricted POSIX permissions (`0600`).
   * Sent automatically by the Cluaiz App, so a local client needs no setup.

### 2.2 Constant-Time Comparison

To prevent timing side-channel attacks where an attacker could deduce valid token prefixes by measuring microsecond response differentials, all token checks use `constant_time_compare`:

```rust
pub fn constant_time_compare(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
```

### 2.3 Route Enforcement Matrix

Implemented in `api/src/auth.rs` (`auth_middleware`).

| Route | `api_auth.required` off | `api_auth.required` on |
|---|---|---|
| `GET /health` | Open | Open |
| `/v1/hooks/*` (automation webhooks) | The trigger's own secret | The trigger's own secret |
| Everything else: `/v1/cep`, `/mcp`, `/v1/chat/completions`, `/api/chat`, `/api/generate`, `/api/embed`, `/api/ps`, `/api/version`, `/v1/embeddings`, `/v1/audio/*`, `/v1/models`, `/api/tags`, `/api/show`, `/api/pull`, `/api/delete`, `/v1/ingest`, `/metrics` | Open | **Bearer token required (401)** |

Auth on/off, the tokens, the host/IP, the port and CORS are the owner's settings (`permission.json`, `settings.json`). The Engine does not change their defaults and does not force a token. A valid token is the session token or one of `api_auth.tokens`.

Model provider keys (`providers.json`, see [Model providers](../engine/providers.md)) are sent only to their provider's own URL, in the `Authorization` header. They are read from an environment variable, `config/.env` or the file itself, never logged, and lists and errors show them masked. When `api_auth.required` is off and a provider has a key, anyone who can reach the server can use that key through it: `cluaiz provider add`, `cluaiz provider list`, `cluaiz serve` and the `providers.*` replies say so, and the setting stays the owner's. The `providers.*` methods are `admin` scope, so MCP callers do not see them.

What the caller may do comes after authentication, in CEP:

| Caller | Principal | Scopes | Paths |
|---|---|---|---|
| `POST /v1/cep` (HTTP), the C library (`cep_call`) | `owner` | read, write, exec, admin | no roots: any canonical path |
| `POST /v1/cep` with an API key or a company sign-in | `token:<name>`, `oidc:<id>` | the key's scopes (default all); never the owner's methods and settings | any canonical path but the closed ones (section 3.2) |
| `/mcp` and `cluaiz mcp-server` | `mcp` | read only; methods marked `no_mcp` (for example `system.exec`) are not listed | any canonical path but the closed ones (read methods only) |

`system.exec` is an `admin` method, marked destructive and hidden from MCP. Every call needs the owner's approval, and it runs a program with its arguments (`{program, args}`), not a shell line. permission.json `exec` holds the owner's two switches, both off by default: `allow_shell` (accept `{command}`, run by `cmd /C` / `sh -c`) and `without_approval`.

---

## 3. Canonical Paths and Roots

Located in [`api/src/cep/roots.rs`](../../api/src/cep/roots.rs) (path resolution) and [`cep/src/registry.rs`](../../cep/src/registry.rs) (`Call::check_path`). The old `handlers/fs_jail.rs` is gone.

### 3.1 Path Resolution Rules

1. **Relative paths** are joined to the workspace root, never to the process working directory. Drive-relative and root-relative paths (`C:foo`, `\foo`) are refused as ambiguous (`-32602`).
2. **Canonicalization:** the candidate path is canonicalized with `std::fs::canonicalize`, so links and `..` are resolved before any check, and Windows `\\?\` prefixes compare the same.
3. **New files:** for a write to a path that does not exist yet, the closest existing ancestor is canonicalized and the missing parts are folded onto it, so `new/../../outside` cannot keep a workspace prefix.
4. **Links are removed or renamed themselves:** `fs.delete` and `fs.rename` canonicalize the parent and keep the last component (`roots::resolve_entry`), as `rm` / `mv` do. Deleting a link to a folder removes the link; the folder and its files stay. Reads and writes still follow links, and the canonical target must be inside the roots.

### 3.2 Roots and approvals

* Every method that touches a path (`fs.*`, `workspace.*`, `models.*`, `system.plan`, tool install roots) calls `Call::check_path` on the canonical path.
* Inside the principal's roots, the call runs. Outside, the principal's `on_denied` decides: `error` gives `-32002 forbidden` (`data.needs: "roots"`), `ask` gives `-32003 approval_required` with an approval id.
* The Cluaiz home is the owner's (`roots::closed`, `cep/src/closed.rs`). Every other caller gets of it, as files, only `workspace` and `models`, and reads `tools` and `CLUAIZ.md`; chats, users, logs, prompts and programs are reached by their own methods, which know whose they are. The nearest named folder decides, so one of the caller's own roots inside the home (a run's files, a folder the owner allowed an automation) is open to it. `session.token`, the `config` folder (API keys, provider keys, settings), `backups`, the folder of `ops.backup_dir`, the files of a local store and, on Linux, `/proc` stay closed with any scope and any roots. The answer is `-32002 forbidden` with `data.needs: "owner"`; a listing leaves the closed files out; deleting, moving, copying or opening as a project a folder that holds one is refused (`Call::check_tree`), and so is a write into what is only read (`Call::check_write`).
* In a project, `.agents/automations/` and `.agents/project.json` are written by another caller only through `automations.*` and `projects.*`: an automation runs with the permissions the owner confirmed, and these methods ask for them (`project_record` in `api/src/cep/methods/fs.rs`).
* A document or attachment (`/v1/ingest`, a file in a chat, an image, a sound) sent by path is a file its sender reads: for a caller other than the owner the same paths are closed, and for everyone the ones that hold keys, because the text would go into an answer or to a model (`utils::authorize_source`).
* A folder of this machine named as a network share, a short (8.3) name, another case, a link or a junction is compared by the file it leads to (`roots::resolve`).
* An approval (`approvals.approve`) is bound to the principal, the method and a digest of the params, is used once and expires after 5 minutes. One approval covers every path checked inside the same call (for example both paths of `fs.copy`).

---

---

## 4. Capability-Based Tool Approval & HITL Streaming

Located in [`agents/src/registry/types.rs`](../../agents/src/registry/types.rs) and [`api/src/handlers/chat/agent_loop.rs`](../../api/src/handlers/chat/agent_loop.rs).

### 4.1 Capability Declarations

Tools declare capabilities explicitly in their metadata:
* `exec`: Running system binaries, CLI commands, or scripts.
* `fs_write`: Mutating, writing, or deleting files on disk.
* `network`: Inbound or outbound network socket operations.

**Default-Deny Rule:** Any tool with undeclared capabilities (`capabilities.is_empty()`) requires explicit user approval by default under `sandboxed` and `strict` modes, except a WebAssembly plugin in `sandboxed` mode: it runs closed in and reaches only what its declared permissions allow, so with none declared it can reach nothing (the clock and the OS name only). All MCP (Model Context Protocol) external tools require approval under `sandboxed` and `strict` modes.

### 4.2 What is approved is what runs

1. Before tool execution, the engine yields an SSE chunk `permission_request` containing:
   * `request_id`: Unique UUID.
   * `tool_name`: Exact tool name.
   * `capabilities`: Declared capability list.
   * `parameters`: Fully expanded, untruncated JSON payload.
2. The agent loop pauses and awaits a signal on an in-memory `tokio::sync::oneshot` channel.
3. When the user approves via `approvals.approve`, the engine resumes and executes the **exact stored parameters** received during the pause. The model cannot alter the payload between approval and execution.
4. A request nobody answers ends after 120 seconds and the tool does not run. The rest of that turn asks nothing more: further calls that need approval are refused at once, so a client with nobody at the screen waits once, not once per retry of the model.

---

## 5. Safe Configuration Deserialization

Located in [`engine/core/src/settings.rs`](../../engine/core/src/settings.rs) and [`security/src/permission_schema.rs`](../../security/src/permission_schema.rs).

Configuration files (`settings.json`, `permission.json`, `hardware_profile.json`) prioritize human-editable JSON with `serde` defaults as the primary source of truth:
* Prevents binary layout mismatches (`rkyv` offset desync) caused by struct field additions across versions.
* Eliminates out-of-memory aborts caused by unvalidated binary zero-copy deserialization.

---

## 6. Security matrix and execution boundary

Located in [`agents/src/execution/policy.rs`](../../agents/src/execution/policy.rs) and [`agents/src/registry/types.rs`](../../agents/src/registry/types.rs).

Cluaiz enforces a two-tier security governance model combining **Global Agent Mode** (`permission.json`) with **Tool-Level Policies** (`tools_registry.json`).

### 6.1 Architectural Decision Flow

```mermaid
flowchart TD
    Req["Tool / Terminal Request"] --> CheckDestructive{"On the hard-deny list?\n(format c:, rm -rf /, dd if=)"}
    CheckDestructive -->|Yes| HardDeny["Denied in every mode"]
    
    CheckDestructive -->|No| CheckMaster{"Master Security Mode\n(permission.json)"}
    
    CheckMaster -->|full_access| ToolFullCheck{"Tool Mode == require_approval?"}
    ToolFullCheck -->|Yes| PromptUser["Ask the user (approval card)"]
    ToolFullCheck -->|No| AutoRun["Runs without asking"]
    
    CheckMaster -->|strict| ToolStrictCheck{"Tool Mode == always_allow?"}
    ToolStrictCheck -->|Yes| AutoRun
    ToolStrictCheck -->|No| PromptUser
    
    CheckMaster -->|sandboxed| CheckJail{"Target path inside the workspace?"}
    CheckJail -->|Outside Workspace| OutsideCheck{"Tool Mode == always_allow?"}
    OutsideCheck -->|Yes| PromptOutside["Ask the user (outside the workspace)"]
    OutsideCheck -->|No| PromptOutside
    
    CheckJail -->|Inside Workspace| ToolSandboxCheck{"Tool Policy"}
    ToolSandboxCheck -->|always_allow| AutoRun
    ToolSandboxCheck -->|require_approval| PromptUser
    ToolSandboxCheck -->|inherit| CapCheck{"Safe Read vs Mutative/Exec?"}
    CapCheck -->|Safe Read (cat, git diff)| AutoRun
    CapCheck -->|Mutative / Exec / Shell / MCP| PromptUser
```

### 6.2 The nine combinations

The inside-the-workspace column is tested combination by combination in `agents/src/registry/types.rs` (`requires_approval`).

| # | Global Mode (`permission.json`) | Tool Mode (`tools_registry.json`) | Inside the Workspace (Read / Edit / Build) | Outside the Workspace (Host / System Path) | Harmful / Destructive Action (`rm -rf`, `format`, delete) |
| :---: | :--- | :--- | :--- | :--- | :--- |
| **1** | **`full_access`** | **`always_allow`** | Runs without asking | Allowed | Hard-deny list refused; other deletes ask |
| **2** | **`full_access`** | **`inherit`** | Runs without asking (follows the global mode) | Allowed | Hard-deny list refused |
| **3** | **`full_access`** | **`require_approval`** | Asks (the tool is set to ask) | Asks | Hard-deny list refused; other deletes ask |
| **4** | **`sandboxed`** *(Default)* | **`always_allow`** | Runs without asking (the tool is trusted in the workspace) | Asks | Hard-deny list refused; other harmful actions ask |
| **5** | **`sandboxed`** *(Default)* | **`inherit`** | Reads run; changes and commands ask unless the tool declares them | Asks | Hard-deny list refused; recursive delete asks |
| **6** | **`sandboxed`** *(Default)* | **`require_approval`** | Asks every time | Asks | Hard-deny list refused; delete asks |
| **7** | **`strict`** | **`always_allow`** | Runs without asking (the user trusted this tool) | Asks | Hard-deny list refused; delete asks |
| **8** | **`strict`** | **`inherit`** | Asks for every command and write | Refused or asks | Hard-deny list refused |
| **9** | **`strict`** | **`require_approval`** | Asks (both the global mode and the tool ask) | Refused or asks | Hard-deny list refused |

### 6.3 Core Security Doctrines

1. **The Workspace Privilege Boundary:** The workspace root is the default trust zone. Crossing out of the workspace requires human verification in `sandboxed` and `strict` modes.
2. **Hard-deny list:** even in `full_access`, commands that match the list (`format c:`, `rm -rf /`, `diskutil eraseDisk`, fork bombs and the catalog below) are refused on Windows, Linux and macOS. The check matches the command text (`agents/src/execution/policy.rs`, `policy_rules.rs`), so it stops the listed patterns, not every harmful command.
3. **Sensitive paths:** a command that names a sensitive path (`~/.ssh`, `~/.aws/credentials`, `~/.kube/config`, `/etc/shadow`, `system32/config`, macOS Keychains) is refused for tools in `inherit` mode. A tool set to `always_allow` skips this check.

### 6.4 Cross-Platform Hard-Deny Catalog

The following operations are prohibited unconditionally across all 3 major platforms:

* **POSIX / Linux / macOS**:
  * Root & Home Directory Destruction: `rm -rf /`, `rm -rf /*`, `rm -rf ~`, `rm -rf $HOME`
  * Raw Disk Wiping & Partition Formatting: `mkfs`, `mkfs.ext4`, `mkfs.xfs`, `mkfs.btrfs`, `mkfs.vfat`
  * Raw Device Zeroing & Overwrites: `dd if=/dev/zero`, `dd if=/dev/urandom`, `dd if=/dev/null`, `dd of=/dev/sd*`, `dd of=/dev/nvme*`, `> /dev/sda`
  * Process Starvation & Fork Bombs: `:(){ :|:& };:`, `:(){ :|: & };:`
  * Forced Kernel Shutdown & Halts: `shutdown -h`, `shutdown -r`, `init 0`, `init 6`, `poweroff`, `reboot`, `halt`
  * System Permission Tampering: `chmod -R 777 /`, `chmod -R 000 /`, `chown -R` on `/`
* **Windows**:
  * Volume & Disk Formatting: `format c:`, `format d:`, `format /q`
  * System Drive Wiping: `rmdir /s /q c:\`, `rmdir /s /q c:/`, `rd /s /q c:\`, `rd /s /q c:/`
  * Windows Directory Deletion: `del /f /s /q c:\windows`, `del /f /s /q c:/windows`, `del /f /s /q c:\*`
  * Scripted Storage Destruction: `diskpart`, `Clear-Disk`, `Initialize-Disk`, `Remove-Partition`, `Format-Volume`
  * Host Shutdown & Reboot: `Stop-Computer`, `Restart-Computer`, `shutdown /s`, `shutdown /r`
* **macOS**:
  * Volume & Partition Destruction: `diskutil eraseDisk`, `diskutil reformat`, `diskutil unmountDisk force`
  * Firmware & NVRAM Wiping: `nvram -c`
  * System Integrity Protection Tampering: `csrutil disable`

### 6.5 3-Stage Tool Execution Lifecycle

Tool invocations in Cluaiz stream through 3 formal stages:

```mermaid
sequenceDiagram
    participant LLM as Agent Loop (LLM)
    participant Engine as Cluaiz Engine
    participant OS as Subprocess (Host OS)
    participant UI as Desktop Client / Web UI

    LLM->>Engine: Tool Call Emitted (e.g. run_command)
    Note over Engine: Stage 1: PENDING
    alt Approval Required
        Engine->>UI: SSE permission_request (status: pending_approval)
        UI-->>Engine: User Decision (Approve / Deny)
    else Auto-Approved / Safe
        Engine->>UI: SSE tool_status (status: pending)
    end

    Note over Engine,OS: Stage 2: RUNNING
    Engine->>UI: SSE tool_status (status: running)
    Engine->>OS: Spawn Process with Sandbox Boundary

    Note over OS,Engine: Stage 3: COMPLETED / ERROR
    OS-->>Engine: Process Exit (Stdout / Stderr / Exit Code)
    Engine->>UI: SSE tool_result (status: completed | failed, latency_ms)
    Engine->>LLM: Resume with XML <tool_response>
```

