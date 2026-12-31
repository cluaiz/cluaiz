# Security Policy

## Supported Versions

Security fixes go to the `main` branch and into the next release.

| Version | Supported          |
| ------- | ------------------ |
| `main`  | :white_check_mark: |
| < 0.4.0 | :x:                |

---

## How the Engine protects you

What the Engine does today. The details are in [Security & Authentication Architecture](docs/architecture/security-and-auth-architecture.md).

### 1. Dual-Token Bearer Authentication
All incoming requests are evaluated through our standard HTTP Bearer token middleware (`auth::auth_middleware`):
* **Configured API keys (`sk-cluaiz-...`):** saved in `permission.json` and managed with `cluaiz token create`, `list` and `remove`.
* **Session token:** created when the Engine starts, in `~/.cluaiz/session.token`, readable only by your user (`0600` on Linux and macOS), so local apps can connect without setup.
* **Constant-time comparison:** tokens are compared with `constant_time_compare()`, so the time a check takes does not reveal how much of a token was right.
* **One rule for every route:** only `/health` is open, and an automation webhook (`/v1/hooks/...`) checks the secret of its trigger; every other route, CEP (`/v1/cep`, `/mcp`) included, follows the owner's `api_auth.required` setting. What a caller may then do is CEP's scope and path check, and `system.exec` asks the owner on every call.

### 2. Canonical paths and roots
Every path is canonicalized and checked against the caller's roots before it is used (the owner's own HTTP and C library calls have no roots; see the principal table in the architecture document):
* **Canonical paths:** every path is resolved with `std::fs::canonicalize` before it is checked, so symlinks, `../` sequences and Windows extended-length prefixes (`\\?\`) are resolved first.
* **Closest existing parent:** before a new file is created, the closest folder that already exists is checked, so a new path outside the workspace is refused.
* **The Cluaiz home is the owner's:** an API key, a company sign-in or an MCP client opens only the workspace, the models and, to read, the installed tools and `CLUAIZ.md`. Chats, users and settings are reached through their own methods, which check whose they are. The session token, the `config` folder and the backups are never read as an attachment.
* `fs.delete` and `fs.rename` act on a link itself, never on its target. See [Security & Auth Architecture](docs/architecture/security-and-auth-architecture.md) and the [CEP reference](docs/api/cep/README.md).

### 3. Capability-Based Human-in-the-Loop (HITL) Gate
Tools declare capabilities (`exec`, `fs_write`, `network`). Under `sandboxed` and `strict` modes:
* Any tool invocation declaring sensitive capabilities or undeclared MCP operations automatically pauses the token generation stream.
* A transparent `permission_request` SSE chunk is delivered to the client with the exact, unmutated parameters.
* Execution resumes only when the owner answers with CEP `approvals.approve` (or `approvals.reject`).

### 4. OS sandbox and WebAssembly
* **OS sandbox (`os_sandbox` in `permission.json`):** agent commands, MCP servers and native plugins run confined to the project folder: bubblewrap on Linux, `sandbox-exec` on macOS, an AppContainer on Windows. With `auto` (the default) they are confined on Linux and macOS when the system's tool is there, and run as normal processes with the user's access otherwise and on Windows; with `required` they are confined on every platform or refused. Details: [permission.json](docs/engine/permission.md#approvals-and-the-os-sandbox).
* **WebAssembly plugins** run inside the Engine with no file or program access and with instruction and memory limits.

---

## Reporting a Vulnerability

If you find a vulnerability or a way around a protection, **please do not open a public issue.** A public report puts everyone running the Engine at risk.

Instead, report it privately:
1. Use GitHub's **Report a vulnerability** button on the [Security tab](https://github.com/cluaiz/cluaiz/security).
2. Include clear, step-by-step instructions to reproduce the vulnerability.
3. Detail the impact (e.g., directory jail escape, unauthorized command execution, or timing side-channel).

Every report is read. There is no fixed response time; when a report is confirmed, the fix and the time it is made public are agreed with you.