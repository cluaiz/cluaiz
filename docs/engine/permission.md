<!-- name: permission.json
description: The permission.json settings: listen address, API keys, approval mode, OS sandbox and system.exec policy. -->

# permission.json

`permission.json` is in the config folder (`~/.cluaiz/config/permission.json`, or
`<CLUAIZ_HOME>/config/permission.json`). The schema is `security/src/permission_schema.rs`.
Missing fields take their defaults. If the file cannot be parsed, the Engine uses the defaults, logs a
warning with the place of the error (never a value of the file), and copies the broken file to
`permission.json.broken` so its settings can be recovered. One setting is kept: a file that is JSON and has
`api_auth.required: true` leaves login required. A save writes a temporary file and renames it, so a crash never leaves a cut file.

Change it with `cluaiz permission …`, `cluaiz token …`, `cluaiz model set-chat|set-vector`, or
from the App settings screen.

## Fields the Engine uses

| Field | Default | What it does |
|---|---|---|
| `active_slots` | `{}` | The model chosen for each slot (`chat_slot`, `embed_slot`, `audio_slot`). A slot wins over `chat_models` / `vector_models` |
| `chat_models.text` | none | Default chat model (`model: "auto"` in a chat request) |
| `vector_models.text` | none | Default embedding model for `/v1/embeddings` when the request names none |
| `stream_telemetry` | `false` | Adds usage and timing details to chat responses |
| `model_header_info` | `false` | With `stream_telemetry`, also adds which models are loaded |
| `lazy_load_model` | `true` | `true`: load the chat model on the first request. `false`: start loading it when the server starts (the port opens without waiting) |
| `api_port` | `8000` | HTTP port of `cluaiz serve` |
| `api_host` | `0.0.0.0` | Address the server listens on. The `CLUAIZ_HOST` environment variable wins |
| `connection_protocol` | `http` | Shown by `cluaiz serve` |
| `api_auth.required` | `false` | `true`: every request needs a bearer token (the session token or an API key) |
| `api_auth.tokens` | `[]` | API keys, at most 5, each `{ "name": "ci-bot", "token": "sk-cluaiz-…" }` (`cluaiz token create --name ci-bot`, `list`, `remove`). A key also saves the `user` it signs in: a new one for each key, or one that has a key already (`--user`). A user sees its own sessions and what is shared with it, not the owner's |
| `agent_security_mode` | `sandboxed` | Approval rule for tool calls, used by the App, the API chat and the terminal agent: `full_access`, `sandboxed` (workspace-gated) or `strict` |
| `exec.allow_shell` | `false` | CEP `system.exec` also accepts a shell line, not only a program with arguments. The terminal of a project in the App needs it; switched off, `system.terminal_input` is refused too |
| `exec.without_approval` | `false` | CEP `system.exec` runs without the owner's approval of each call |
| `os_sandbox` | `auto` | OS confinement of agent commands, MCP servers and native plugins. `auto`: confine on Linux (bubblewrap) and macOS (sandbox-exec), not on Windows; `required`: confine on every platform or refuse to run the command; `off`: never. Change with `cluaiz permission os-sandbox <mode>`; `CLUAIZ_OS_SANDBOX` wins for one run. Applies from the next command. Ubuntu 23.10 and later block bubblewrap until `/etc/apparmor.d/bwrap` holds `abi <abi/4.0>, include <tunables/global> profile bwrap /usr/bin/bwrap flags=(unconfined) { userns, }` (loaded with `sudo apparmor_parser -r /etc/apparmor.d/bwrap`); without it commands run unconfined (auto) or are refused (required) |

## Network access and API tokens

![permission.json has the file and a server copy loaded at boot; the CLI writes only the file, CEP writes both](../assets/engine/permission-copies.png)

The defaults are a design choice. You decide who can reach the server, the same way you do with a
database server.

**Who can reach the server.** `api_host` is `0.0.0.0`, so the server listens on every network address of
the machine. Your own computer reaches it at `http://localhost:8000`. Other devices on the same network,
a Docker container, or a phone running the App reach it at the machine's address (for example
`http://192.168.1.20:8000`). A cloud server reaches it at its public address, unless its firewall blocks
the port.

- Listen only on this computer: set `"api_host": "127.0.0.1"` in `permission.json`, or start once with
  `CLUAIZ_HOST=127.0.0.1 cluaiz serve`.
- Change the port: `cluaiz permission port 8011`, or `CLUAIZ_PORT=8011` for one run.

**Who may use the server.** `api_auth.required` is `false`, so every request is answered without a token.
Turn tokens on whenever other people or programs can reach the port: on a shared network, on a cloud
server, or when anything on the machine should not use the Engine freely.

```bash
cluaiz token create --name ci-bot   # makes an API key named ci-bot and turns the guard on (api_auth.required = true)
cluaiz token list          # shows the keys by name and hint (at most auth.max_api_keys, default 5)
cluaiz token show --all    # prints plain keys in full; a hashed key only by its hint
cluaiz token remove <key>  # removing the last key leaves api_auth.required as it was
```

A server that is already running keeps the setting it started with: restart `cluaiz serve` after
`cluaiz token create` (recorded 2026-11-21: HTTP 200 without a key before the restart, 401 after). The CEP
method `tokens.create` (owner only) adds a key to the running server at once but does not turn the guard on.

**Upgrading from 0.2.0.** The API keys of 0.2.0 end with the upgrade, and login stays as it was. If it was on,
the App on the same computer connects as before (it reads the session token itself). Make a new key for every
other client with `cluaiz token create --name <name>` and restart `cluaiz serve`, or with `tokens.create` in the
running server, called with the token that `cluaiz token session` shows. Set the other fields of this file that
you had changed again; the old values are in `permission.json.broken`.

With the guard on, every request sends the key as a bearer token:

```bash
curl http://localhost:8000/v1/models -H "Authorization: Bearer <your key>"
```

- `/health` always answers without a token, so uptime checks keep working.
- A program on the same computer can use the session token instead of an API key. The Engine writes a
  new one to `session.token` in the Cluaiz home (`~/.cluaiz/session.token`) each time it starts, and
  the App reads it from there. `cluaiz token session` prints it (for example to paste into the App in a
  browser, which cannot read files). The Engine never creates an API key on its own.
- When tokens are off and provider keys are saved, `cluaiz serve` prints a warning: anyone who can reach
  the port can then use those keys.

The code: `security/src/permission_schema.rs` (defaults), `api/src/lib.rs` (host and port),
`api/src/auth.rs` (the token check).

### API key security

Each rule below is a setting. The defaults keep the behaviour from before the rules existed. Change the
`auth` settings with `config.set` section `auth` (or `cluaiz config`); change a key's own rules when you
make it with `tokens.create`.

| Setting | Default | What it does |
|---|---|---|
| `auth.key_storage` | `plain` | `plain` keeps each key in `permission.json`, so `tokens.show` can show it again. `hash` keeps only its SHA-256 and a hint (`sk-cluaiz-…9a1f`); the key is shown once, in the `tokens.create` or `tokens.rotate` reply |
| `auth.rate_limit.enabled` | `false` | Turns on `limits` for keys without their own limits, and `failed_auth_per_minute` |
| `auth.rate_limit.limits` | `[{"max_requests": 60, "window_seconds": 60}]` | At most `max_requests` per window of `window_seconds`. Several at once work, for example per minute and per day |
| `auth.rate_limit.failed_auth_per_minute` | `20` | Wrong keys one client address may send per minute; more get HTTP 429 `too_many_failed_auth`, and every API key from that address is refused until the minute ends; the owner's session token still passes |
| `auth.access_log` | `denials` | `denials`, `all` or `off`: what goes into `access.jsonl` in the Cluaiz home |
| `auth.alert_bad_keys_per_minute` | `10` | Wrong keys from one address in one minute that raise a `bad_key_burst` alert |
| `auth.alert_expiry_days` | `7` | A key used within this many days of its expiry raises an `expires_soon` alert |
| `auth.invite_days` | `7` | Days an invitation to an organisation is good for when `invites.create` names no other number (1 to 365) |
| `auth.max_picture_kb` | `200` | Largest picture of a user, in KB, that [`users.update`](../api/cep/system/users/users.update.md) takes (1 to 2048) |
| `auth.app_access` | `true` | Off: requests whose `Origin` is the App's window (`tauri://localhost`, `http://tauri.localhost`, `https://tauri.localhost`) get HTTP 403 `app_access_off` |

Per key (`tokens.create`):

- `expires_in_days` 7, 30 or 90, or `expires_at` (a date or an RFC 3339 time). Default: no expiry. An
  expired key gets HTTP 401 with `"code": "token_expired"`.
- `sources`: `any` (default) or `loopback` (only from this machine). A loopback key used from another
  address gets HTTP 403 `source_not_allowed`.
- `scopes` (`read`, `write`, `exec`, `admin`) and `groups` (CEP method groups such as `models`, `sessions`):
  which CEP methods the key may call. Default: all. A refused call is the CEP error `forbidden`. No scope lets
  a key change the login, section `auth`, the approval mode, the sandbox or `exec` with `config.set`, or open the owner's files (below): these stay the owner's. These
  limit CEP (`/v1/cep`) only: the OpenAI and Ollama style routes (`/v1/chat/completions`, `/api/chat`, ...)
  stay open to every valid key.
- `rate_limits`: the key's own list of limits. It replaces `auth.rate_limit.limits` for this key and
  applies even while `auth.rate_limit.enabled` is off.

Switching `auth.key_storage` from `plain` to `hash` converts every stored key at once. The Engine first copies
`permission.json` to `permission.json.bak-<time>`; the `config.set` reply has a `note` with the count and the
backup path. Delete that backup when you no longer need it: it holds the plain keys. Switching back from
`hash` to `plain` cannot bring keys back, because a hash cannot be turned into a key: hashed keys stay hashed
and keep working, and new or rotated keys are stored plain. A lost hashed key is replaced with
`tokens.rotate`, the way GitHub, Stripe and OpenAI handle lost keys.

**Invitations.** An organisation's admin invites a person with [`invites.create`](../api/cep/system/invites/invites.create.md)
and gives them the code (`inv-cluaiz-…`). The code works once and ends after `auth.invite_days`. A person who has a
key accepts it with [`invites.accept`](../api/cep/system/invites/invites.accept.md) and joins as the user they are. A
person without a key sends the code as the Bearer token of the same call and gets a user and an API key; only the
Engine's owner makes invitations that do this. Until it is accepted, a code opens `invites.show` and `invites.accept`
and nothing else: any other method is `forbidden`, any other route answers HTTP 403 `invitation`. `permission.json`
keeps only the SHA-256 of a code.

**A person who leaves.** [`orgs.remove_member`](../api/cep/system/orgs/orgs.remove_member.md) takes a person out of one
organisation and leaves their keys, which may serve other organisations. With `end_keys: true` the Engine's owner ends
every key of the person in the same call, for the whole Engine. An admin of the organisation who is not the Engine's
owner cannot send it, and the owner's own access is never ended.

**Request limits.** The limits use fixed windows counted from the Unix epoch: a window of 3600 seconds runs
from one full hour to the next. The reset time is therefore exact and the same for every client. Up to twice
a limit can pass around a window's edge (the end of one window and the start of the next). A request over a
limit gets HTTP 429 with `Retry-After` (seconds) and `X-RateLimit-Limit`, `X-RateLimit-Remaining` and
`X-RateLimit-Reset` (Unix seconds). A request inside the limits carries the same three headers for its
tightest window. `tokens.list` shows each limit's `remaining` and `reset_at`. The counters live in memory
and start again when the Engine restarts. The access log is for people to read; the limits never count from it.

**What a key opens as a file.** Of the Cluaiz home a key gets, with `fs.*` and as an attachment:

| Folder | A key with the scope |
|---|---|
| `workspace` | reads and writes. `.agents/automations/` and `.agents/project.json` of a project are changed with `automations.*` and `projects.*`, which ask the owner where it matters |
| `models` | reads and writes |
| `tools`, `CLUAIZ.md` | reads; the owner changes them |
| everything else: chats, users, logs, settings, backups, the session token | the owner only |

A key works with its own chats, their attachments and what is shared with it through `sessions.*`, `context.*`,
`chat.*` and `kv.*`. A SQLite store and the folder of `ops.backup_dir` are the owner's wherever they are. The same
holds for company sign-ins, MCP clients and automations; an automation also reads the files of its own run and the
folders the owner allowed it.

**A key is not a user of the operating system.** Outside the Cluaiz home a key with the `read` or `write` scope
works on every file the Engine can reach, and tools that run with the `exec` scope are programs of the user who
started the Engine. Give a key only the scopes its program needs, and give the Engine its own system user when a
program you do not trust holds a key with `write` or `exec`.

**What cannot be enforced.** A client name or `User-Agent` header can be faked, so "only the CLI" or "only the
App" cannot be enforced for an API key. The real controls are `sources: loopback`, `scopes` and `groups`, and
the owner's session token, which only programs that can read the Cluaiz home have. `auth.app_access` checks
the browser `Origin` header: the App's window sends it and cannot change it, but any program outside a
browser can send any `Origin` or none, so it stops the App, not a determined client.

**Access log and alerts.** One JSON line per outcome (time, key name or `unknown`, client address, user
agent, route, result: `ok`, `bad_key`, `expired`, `rate_limited`, `source_denied`, `scope_denied`,
`app_denied`) goes to `access.jsonl`, rotated at 10 MB with 3 old files kept. It never holds a key or a request
body. Read it with `security.access` (filters: key, address, result, from, to) and `security.summary` (per
key and address; an address that never signed in with a valid key is `known: false`). Alerts (`rate_limited`,
`bad_key_burst`, `new_ip`, `expires_soon`) are sent as the Engine event `security.alert_raised` (`system.events`)
and kept in `security-alerts.json`: `security.alerts`, `security.alerts_read`, `cluaiz security alerts`.
The same alert is not raised again within 10 minutes. A key's last use is kept in
`config/api_key_usage.json` (written at most once a minute) and shown by `tokens.list`.


## Approvals and the OS sandbox

Two separate checks guard every command an agent or a tool runs:

1. **Approval policy** (`agent_security_mode`): whether the command may run at all: allowed, asked
   about, or refused.
2. **OS sandbox** (`os_sandbox`): what the running process can touch. On Linux (bubblewrap) and macOS
   (sandbox-exec) it sees the project folder and the system, not your home folder, `~/.ssh`, `~/.aws` or
   Cluaiz's own files; network only when allowed. Windows uses an AppContainer in `required` mode.

![The agent wants to run a command; the approval policy decides whether it runs, then the OS sandbox decides what it can touch: the project folder, not the home folder, ~/.ssh, ~/.aws or Cluaiz's files](../assets/engine/two-walls.png)

Inside the project folder, git's hooks (`.git/hooks`) and config (`.git/config`) stay read-only, and the
`.git` folder cannot be moved or replaced, on every platform. Git runs hooks, and programs the config
names (`core.hooksPath`, `core.fsmonitor`), when you commit later outside the sandbox, so a confined
command must not be able to plant them. The rest of `.git` (objects, index, branches) stays writable.

A workspace that is the Cluaiz home or a folder above it would show Cluaiz's own files (the session
token, the config with provider keys) to the command, so it is never confined: `auto` runs the command
unconfined with a warning, `required` refuses it. With no project open, the Engine's workspace is the
empty folder `~/.cluaiz/workspace`, which is confined as usual.

An approval says "yes, run it"; the sandbox still applies after that. Platform details, tests and
limits: [agents/src/execution/README.md](../../agents/src/execution/README.md#os-sandbox-os_sandboxrs-2026-11-20).
Messages and fixes: [Troubleshooting](../get-started/troubleshooting.md#agent-commands-and-tools).

## Related

- Execution policy for commands: `agents/src/execution/policy.rs` (destructive commands are always refused).
- Audit log of write, exec and admin calls: `security/src/audit.rs`, CEP `system.audit`.
- Security overview: [security-and-auth-architecture.md](../architecture/security-and-auth-architecture.md).
