<!-- name: api/src/cep
description: The Engine side of CEP (JSON-RPC 2.0): method context, every Engine method, the /v1/cep and /mcp doors, and the hook for outside layers. -->

# CEP methods of the Engine (`api/src/cep/`)

Organisation rule reads/writes and the organisation part of an agent prompt use
`directory::org_rules` / `set_org_rules`. They use the configured primary and
retain native files; primary failures stop prompt assembly rather than silently
dropping the organisation's instructions. Existing member/admin checks and the
256 KiB write limit are unchanged.

Run127: the isolated agent-rule assembly test passed1/1 (0.46s). The full
release API library passed134, failed0, with1 existing ignored test (2.65s).
It checks DB rules precede local session instructions, foreign-org rows stay
hidden and primary failure stops assembly. No model inference is used.

`prompts.*` reads the configured record primary after agents registers the core
override hook. List/get/history return `prompt_not_read` for primary read errors;
they do not report successful default text or empty history for a failed database
read. Set/reset retain native copies and the existing record primary/replicas/
outbox. Prompt ids on the wire stay the same; database keys include the working
organisation of the Engine owner. These remain shared Engine instructions;
the callback does not add per-caller prompt settings. Reset removes current
text while preserving its bounded history.

Run126: release API library tests passed133, failed0, with1 existing ignored test
(0.41s). `cargo test --release -p cluaiz-api --test cep_prompt_storage` passed1/1
(4.69s), using the real router and isolated subprocess home without a server
port. It covers prompt CRUD/history, invalid input and explicit errors from all
five methods during a primary outage. See [the storage benchmark](../../../test/benchmarks/memory-and-storage.md).

Workspace scans return `project_memory_unavailable` when their fact primary
cannot be read; `workspace.memory` also returns item-read errors rather than
successful empty text. Remember and forget retain native Markdown copies and
use the existing project-scoped record primary, replicas and outbox.

The Engine side of CEP (Cluaiz Engine Protocol, JSON-RPC 2.0): the context every method gets, every method of
the Engine (one file per group in `methods/`), the HTTP door `POST /v1/cep`, the MCP door `POST /mcp`, and the
hook that lets layers outside the Engine (Automation) add their own methods. The protocol itself (envelope,
registry, dispatcher, principals and scopes, approvals, tasks, discovery, audit) is the `cluaiz-cep` crate
([`cep/`](../../../cep/)); this folder only registers methods and serves them.

`sessions.messages` reads native Engine and CLI transcripts for sessions
without App message records. The first App write preserves the visible
transcript and records edits or deletions in the same session.

User and organisation methods read the configured primary. Database failures are
returned as store errors; organisation membership is checked on those records.
Session creation propagates profile-store errors instead of choosing a stale
organisation. Existing session access keeps its header-owner policy.
Activity reads run on blocking workers and report primary-store failures. The
owner-only totals policy and per-user day/usage filtering are unchanged.
`notes.*` and `projects.*` answer only for what the caller may open (`Note::role`, `Project::role`: the one
access rule, `directory::role`); anything else is "not found". A chat request that names a project its
caller has no role in goes on without that project (`handlers/chat/mod.rs::opens_project`).

`notes.*` reads and writes use the configured note primary through `NoteStore`;
read failures return `notes_unavailable` instead of an empty note list.
Agent-definition reads and writes use their configured primary, retaining the
existing session gates. Session/agent deletion clears descendant definition
records before the existing session cleanup. Definition-store errors propagate.
Project methods read primary metadata and return store errors instead of falling
back to stale local JSON. Mutations retain the project's portable metadata file.

![One CEP call: transport, envelope, registry, principal, method, approval or task, audit](../../../docs/assets/api/cep-call.png)

## At a glance

- **Platform Support:** Windows, Linux, macOS.
- **Reusability Level:** Global gateway for Engine control. The App, the website, the C library
  (`cep_call`, `ffi/`) and MCP clients all reach the Engine through it.
- **Reference:** [docs/api/cep/](../../../docs/api/cep/README.md), one page per method; the
  front matter of each page and `openrpc.json` are generated from this registry by
  `api/tests/cep_docs.rs`.

## How it works

```mermaid
flowchart LR
    HTTP["POST /v1/cep<br/>http.rs (behind auth)"]
    MCP["POST /mcp<br/>mcp.rs (principal: mcp)"]
    FFI["cep_call<br/>ffi/"]
    ENG["engine()<br/>mod.rs"]
    REG["methods::registry()<br/>methods/mod.rs"]
    EXT["extensions.rs<br/>Automation's automations.*"]
    DISP["cluaiz-cep dispatcher<br/>scope · roots · approval · task · audit"]
    METH["methods/&lt;group&gt;.rs<br/>handler(CallCtx, Call, Params)"]
    STATE["AppState<br/>EngineHost · settings · stores"]
    ROUTES["Shared code<br/>handlers/chat · handlers/audio · providers"]

    HTTP --> DISP
    MCP --> DISP
    FFI --> DISP
    ENG --> REG
    ENG --> EXT
    REG --> DISP
    EXT --> DISP
    DISP --> METH
    METH --> STATE
    METH --> ROUTES
```

## Interface
- **`mod.rs`:** `CallCtx { state, remote }` (what a method gets besides its params; `remote`: the request came from another machine),
  `CepEngine`, `engine()` (registry + extensions + approval store with a 5-minute answer time +
  task store: 8 running per caller, kept 1 hour by default, 24 hours at most + audit file),
  `error_from_response` (a route's error as a CEP error: 400/422 → invalid params, 401, 403,
  404, 409, 413, else unavailable).
- **Registering a method:** `registry.add(name, Meta::new(Scope, description).error(..)
  .example(params, result) …, handler)`. `Scope` is `Read`, `Write`, `Exec` or `Admin`; `Meta`
  also marks `destructive`, `idempotent` and `no_mcp`. The examples become the docs pages.
- **Principals** (`cluaiz-cep`): `owner` (all scopes, no roots), `token:<name>`,
  `extension:<id>`, `mcp` (read-only methods). Past its roots a principal gets `forbidden` or an
  approval request, by its `on_denied`.
- **Export Type:** Rust inside `cluaiz-api`; JSON-RPC over HTTP, MCP over HTTP, C through `ffi/`.
- **Dependencies:** `cluaiz-cep`, `axum`, `serde_json`, `cluaiz_security` (audit, tokens,
  permission.json), and the Engine crates each group calls.

## Files
- `http.rs`: `POST /v1/cep`, a request or a batch. Behind the auth middleware like every route,
  so the owner's `api_auth.required` decides who gets here. The middleware names the caller
  (`auth::Caller`): the session token, or any request while authentication is off, is the owner; an API
  key is the principal `token:<name>` (every scope, not owner-only methods) and the memory user the key
  saves, so sharing separates people. The user is not made from the key's name: two names can never be
  one person, a name used again reaches nothing old, and several keys may be one person. Run 102: 28 checks, 0 failed (`test/cloud/runs/2026-12-04-run102-run101-fixes/results/item1_key_users.out`).
- `mcp.rs`: `POST /mcp`, the Engine as an MCP server (Streamable HTTP, JSON responses). A tool
  is a CEP method of the same name with its params schema as `inputSchema`; a call goes through
  the same dispatcher. Methods marked `no_mcp` are not offered. Extensions may add tools. Protocol versions: 2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26. `server/discover` answers `supportedVersions`, `capabilities` and `serverInfo`. A request needs no `initialize` (the server keeps no session); a version in `_meta` (`io.modelcontextprotocol/protocolVersion`) or the `MCP-Protocol-Version` header that is not supported gets error -32022 with `data.supported`. No version at all is accepted as before.
- `extensions.rs`: layers outside the Engine that serve their own methods at `/v1/cep`. The
  program that starts the server installs them (Automation's `automations.*`); they reach the Engine
  only through its public doors. Extension routes get the API's general CORS headers, except those of an
  extension whose `own_origins()` is true: it answers preflight requests and sets the headers itself.
- `roots.rs`: canonical filesystem paths shared by `fs.*` and attachments; authorization is
  `Call::check_path`. `closed` names what is the owner's alone: the Cluaiz home but for the workspace, the models and,
  to read, the tools and `CLUAIZ.md`. A list of what is open was chosen over a list of what is closed, so a new
  folder of the home starts closed. The CEP engine asks for it in every path check (`Engine::with_closed`), so a new method that takes a path is
  covered without code of its own (tests: `api/tests/cep_home_contract.rs`). A method that writes to a path asks
  `Call::check_write`, one that takes a whole folder `Call::check_tree`. `sealed` is closed to the owner too:
  `workspace/.artifact`, where whose an item is stands in its record and only `artifacts.*` reads that. A folder
  list leaves it out (`Call::sealed`), and a delete, move or copy of a folder around it is refused (`Call::check_whole`).
- `methods/mod.rs`: `registry()`, every group registered once. `rpc.discover` and `tasks.*`
  come from `cluaiz-cep`.
- `methods/` groups:

  | File | Methods | What it does |
  |---|---|---|
  | `activity.rs` | `activity.day`, `month`, `overview`, `rebuild`, `usage.get` | What happened, by day and month (model calls with tokens and time, tool steps, files, git commands); `usage.get` adds up model calls per user and model in a range of days (JSON rows or CSV, at most `ops.usage_max_days`) |
  | `approvals.rs` | `approvals.list`, `approve`, `reject` | The owner's answers for every approval: a chat tool call, `system.exec`, a call outside its caller's roots |
  | `audio.rs` | `audio.voices`, `languages`, `run` | Voices and languages of installed speech models; speech and transcription as a task (shares the `/v1/audio/*` dispatch) |
  | `audit.rs` | `system.audit` | Newest lines of the CEP audit log (write, exec, admin calls and denials; params only as a hash) |
  | [`deletion.rs`](deletion.rs) | used by `models.delete`, `fs.delete`, `artifacts.delete`, `sessions.delete`, `tools.uninstall`, `automations.delete` | The optional `mode` (`bin` or `permanent`; default the setting `delete.mode`), the answer `went`, and the errors `no_bin` and `os_permission_denied`. The deletion itself is [`engine/core/src/delete.rs`](../../../engine/core/src/delete.rs). Only things of the machine's own user that are plain files go into the bin: it is that person's bin, and a row of a database cannot be put back from there. Keys, members, providers and caches never go there |
  | `config.rs` | `config.get`, `config.set` | `settings.json` by section (`gguf`, `onnx`, `optimization`, `context`, `storage`, `kv`, `engine`, `embeddings`, `serving`, `voice`, `auth`, `ops`, `agent_files`, `artifacts`, `delete`); `set` changes only the given fields and answers the section as saved; the `engine` section's `api_port` is the port this server listens on (`CLUAIZ_PORT` wins), `saved_api_port` the saved one, and `max_attachment_bytes` the current per-attachment source byte limit (read-only) |
  | `context.rs` | `context.preview`, `report`, `reports`, `jobs` | Dry-run plan of a chat request, a chat's context reports, the idle-time job queue |
  | `fs.rs`, `fs_picker.rs` | `fs.list`, `read`, `write`, `copy`, `rename`, `mkdir`, `delete`, `pick_folder`, `choose_folder` | Files inside the caller's roots; the native folder picker in the foreground (`pick_folder` also makes the folder the workspace, `choose_folder` only returns it) |
  | `kv.rs` | `kv.status`, `delete`, `clear` | Saved KV cache per session (`session_id`) |
  | `memory.rs` | `sessions.events`, `index`, `item`, `search`, `export`, `import`, `delete`, `grants`, `revoke_grants` | A chat's event log, its Chat Map, search (over the chats the caller may open), export/import (a log given back brings no `grant`: tools are allowed on this Engine), deleting a chat with everything derived from it |
  | `sessions.rs` | `sessions.create`, `list`, `files`, `header`, `set_header`, `page`, `messages`, `put_messages`, `put_blob`, `get_blob` | A new session with an id from the Engine (`memory::new_session_id_in`; clients never make ids; `assistant` makes one that is never shared), chat lists (headers across every configured store, filtered by `project_id`, `org_id`, `parent` and `kind` through `memory::SessionFilter`, so an app lists the runs and chats of one automation); `gate` refuses a session id the Engine did not make (`session_not_found`), pages of events from the end, the App's message view (`app.message` events: new and changed messages only, a `write_id` makes a retry harmless), blobs by content; `files` lists what the user sent in every chat the caller may open (`memory::file_index`), works at most `FILES_BUDGET` (500 ms) on lists that are missing and says `building` when some still are |
  | `models.rs` | `models.list`, `inspect`, `load`, `unload`, `load_history`, `delete`, `download`, `discard`, `embedding_room` | Installed models; load and download as tasks (load: weights read as progress, the load steps as events; download: pause and continue); `load_history` pages this machine's loads, refusals, failures and unloads; `unload` frees one loaded model or all of them now (the chat model as `keep_alive: 0` does); `delete` as in `deletion.rs`; `discard` permanently deletes what a stopped download left |
  | `orgs.rs` | `orgs.list`, `get`, `create`, `update`, `add_member`, `remove_member`, `delete` | Organisations; `delete` marks one, and `removal_job` (spawned at start, checks hourly) removes its sessions and folder once its own `deleting_after` has passed. Roles: `owner`, `admin`, `member`, `viewer`; write methods use `gate_write` (sessions.rs), which refuses a viewer. Every reply with an organisation has the name of each person (`name`, `owner_name`), read from the users at each call and not saved in the organisation, so a changed name is never stale; only its own members get such a reply. A name that cannot be read is null and keeps nobody from the list. `remove_member` with `end_keys` also ends every key of the person, for the Engine's owner only, as in `tokens.revoke`; it is off by default because a key belongs to the person and may serve other organisations. It holds the write lock of the permissions to the end. The keys are saved first: a stop in between locks the person out and the same call finishes it, while the other order would leave a working key of somebody who is no longer listed. If the organisation then cannot be saved, the keys are put back. Tests: `api/tests/members_contract.rs` |
  | `org_teams.rs` | `orgs.create_team`, `update_team`, `delete_team`, `leave`, `restore`, `picture` | Teams, leaving, taking back a deletion, logo and banner. A team is a record of its own (`team.json`) with its task, lead, users and projects; a chat opens to a team with its id in the `members` list, which chats already had. `directory::role` and `listed` look both up, so there is one access rule. Every change of an organisation goes through `changed` (orgs.rs), which checks the admin and saves under one lock, because teams are changed by several people at once; before, two calls could undo each other. The pictures are not in the organisation's record, which is read at every access check. Tests: `api/tests/teams_contract.rs` |
  | `profile.rs` | `users.update`, `picture`, `assistant`, `set_assistant` | The settings of the caller's own Assistant, which nobody else reads, and the name, picture and banner a person gives themselves, kept by the Engine so that every device and colleague sees the same ones. Nobody changes another person's, so there is no parameter for it. A picture is PNG, JPEG or WebP by its bytes and by the type it names, at most `auth.max_picture_kb` (200) and 2048 pixels a side, because every colleague's App opens it; SVG can hold scripts and is refused. Lists (`orgs.get`) carry its version only, so a client loads each picture once. Who sees it: `directory::may_see_picture`. Tests: `api/tests/profile_contract.rs` |
  | `agents.rs` | `agents.list`, `get`, `set`, `delete`, `run` | Agents inside a session; `run` is shared with the chat's `agent_run` tool. An agent kept in `.agents/agents/<id>/AGENT.md` of the chat's project, team, organisation or user is offered too: `take_kept` copies it into the chat when it is first asked, so what was said stays with the chat and a later change of the file does not rewrite it |
  | `notes.rs` | `notes.list`, `create`, `confirm`, `pin`, `move`, `invalidate` | Durable notes that outlive a chat |
  | `embeddings.rs` | `embeddings.search`, `get`, `status`, `reindex`, `put_document`, `retract_document` | Search by meaning over what the caller may open; vectors of an event; queue and coverage; documents kept for search (`handlers/embedding_index.rs`) |
  | `prompts.rs` | `prompts.list`, `get`, `set`, `reset`, `history` | The instructions the Engine itself sends to a model, each with an id and a default |
  | `providers.rs` | `providers.list`, `set`, `delete`, `models`, `test` | providers.json; replies never hold a key, only where it comes from; a `warning` when auth is off and keys are set |
  | `storage.rs`, `storage_usage.rs`, `storage_cache.rs` | `storage.usage`, `status`, `clean` | Owner-only background disk and storage usage by 10 kinds (never follows symlinks/junctions or linked project paths; single-flight cache invalidated by model/clean/backup mutations), plus temporary media status and cleanup |
  | `storage_rules.rs` | `storage.session_config`, `set_store`, `unset_store`, `test_store`, `set_rule`, `sync_status`, `sync_now`, `copy`, `switch_primary` | Chat stores and the rules that pick a chat's primary, replicas and assets store; record operations reuse the same outboxes and sync methods (`config/storage.json`); secrets shown back only as `****` (a `****` sent back keeps the stored value); a store is connected once before it is saved; a primary switch flushes both outboxes and checks each copied chat history before it changes the rule. Extensions export and restore native project records for whole-store copies |
  | `artifacts.rs` | `artifacts.save`, `list`, `get`, `update`, `delete`, `restore`, `separate` | What the AI made, each item for its owner ([`agents/src/workspace/artifacts/`](../../../agents/src/workspace/artifacts/README.md)); a path only for the owner on this machine |
  | `projects.rs` | `projects.list`, `get`, `create`, `link`, `update`, `open`, `unlink`, `groups`, `set_groups` | Projects in `<CLUAIZ_HOME>/workspace/` (`.agents/project.json`): Work, the IDE and chats share them by id; `link` returns the project that already has a folder; `update` names the revision it read; `remove` never deletes files |
  | `system.rs` | `system.backup`, `system.info`, `live`, `plan`, `ps`, `update_check`, `events` | The Engine and the machine; `events` reads the Engine event ring (`cep/src/events.rs`) by cursor, with a long poll of at most 30 s; events of an artifact only for callers who may see it. `system.backup` (owner) zips `memory/` and `config/` into `ops.backup_dir` (`agents/src/memory/backup.rs`); restore is `cluaiz restore` with the server stopped. |
  | `system_exec.rs` | `system.exec` | Runs a program on the host: admin scope, never an MCP tool, the owner's approval on every call; a shell line and no-approval are the owner's choices in permission.json. `background` answers with a task (`system_exec/terminal.rs`), `interactive` gives the command a pseudo terminal (`interactive_pty.rs`) |
  | `system_exec/keyboard.rs` | `system.terminal_input` | Sends keys to such a command: the caller's own running task, 1 to 8,192 bytes, never written to the audit log |
  | `invites.rs` | `invites.create`, `list`, `cancel`, `show`, `accept` | Invitations to an organisation: an admin makes one with a role and an end date (`auth.invite_days`, default 7), and its code works once. A person with a key joins as the user they are; a person without one sends the code as the Bearer token (`Caller::Invited`) and gets a user and a key. Only an invitation made by the Engine's owner makes a key, because a key that is an organisation's admin could otherwise make itself more keys. Good only while its maker is an admin there; `orgs.delete` removes those of the organisation. Every change holds the write lock of the permissions from its first read to its save (`tokens.*` too), so one code sent twice at once is accepted once. Tests: `api/tests/invites_contract.rs` |
  | `tokens.rs` | `tokens.list`, `create`, `show`, `rotate`, `revoke` | Named API keys in permission.json; each key signs in a user, a new one or (`user`) one that is known; owner only; never turns auth on or off. At most `auth.max_api_keys` (default 5). Stored plain or as SHA-256 by `auth.key_storage`; `show` refuses a hashed key with `key_hashed`; `rotate` gives a new key under the same name and rules. Per key: expiry, `sources`, `scopes`, `groups`, `rate_limits`. `config.set` section `auth` switching storage to `hash` converts the stored keys after a backup (`key_storage_switched`). |
  | `security.rs` | `security.access`, `summary`, `alerts`, `alerts_read` | The access log and the security alerts (`auth_guard.rs` writes them); owner only. |
  | `tools.rs` (+ `tools/`) | `tools.list`, `discover`, `install`, `uninstall`, `get_settings`, `set_settings`, `call`, `files`, `read_file`, `write_file`, `open_file`, `cache`, `clear_cache` | Skills, plugins and MCP servers by `kind` + `name` (see [`tools/README.md`](methods/tools/README.md)) |
  | `voice/` | `voice.start`, `input`, `events`, `played`, `interrupt`, `pause`, `resume`, `end` | Push-to-talk calls on a chat; the rules are in [`api/src/voice/`](../voice/README.md), these files connect them to sessions, models and settings. `input` and `played` are stream packets (`Meta::stream_packet`): only refused ones reach the audit log |
  | `voice/work.rs` | `work.start`, `status`, `cancel` | Background jobs of a chat: a job is a turn of an agent of the chat, with the tools of the chat (`worker.rs`), while a call goes on |
  | `voice/hands.rs`, `making.rs`, `recheck.rs` | - | The functions the voice of a call has (give out work, look at jobs, stop one); the functions a job has to make things; the second look whether promised work was given out |
  | `voice/hearing.rs`, `say.rs`, `report.rs`, `aside.rs`, `warm.rs` | - | Transcribing while the user talks; what the voice says without being asked; telling the result of a job; a question to the chat model beside the talk; loading the models of a call when it opens |
  | `web.rs` | `web.crawl`, `read`, `request`, `connections`, `connect`, `disconnect` | Websites and external APIs for a project's sources, read by the Engine itself (`agents/src/web`, `plugins::http::call`), so no plugin has to be installed. The project is the one of `path`; a saved key is only for its owner or admin and is in no answer; a write or a call with a key asks for approval of exactly that call |
  | `workspace.rs` | `workspace.get`, `set`, `index`, `item`, `memory`, `remember`, `forget` | The workspace folder, a project's agent files (`AGENTS.md`, `.agents/`) and its sources (`sources/`: saved websites and APIs, listed only for the owner and members of the project's organisation) |
  | `chat/` | `chat.cancel`, `skip_reasoning`, `tools`, `set_tools`, `telemetry` | Control of running chats (`ACTIVE_STREAMS`), their tools and telemetry |

## Failure and recovery
- **Bad params:** `-32602 invalid_params` with the field; each method lists its own errors in its
  `Meta`, and they appear on its docs page.
- **Scope or roots:** `forbidden`, or an approval request the owner answers within 5 minutes.
- **Long work** (`models.download`, `models.load`, `audio.run`): a task; the caller polls `tasks.get` or
  cancels with `tasks.cancel`. At most 8 run at once per caller.
- **A route's error inside a method:** `error_from_response` keeps its message and type.
- **Audit:** write, exec and admin calls and every denial go to the audit file, params only as a
  hash.
- **Adding a method:** register it in its group, add the group to `CATEGORIES` in
  `api/tests/cep_docs.rs` if new, write the page body, then
  `CEP_DOCS_WRITE=1 cargo test --release -p cluaiz-api --test cep_docs` regenerates the front
  matter and `openrpc.json`; without it the test fails while the docs are stale.

## Tests

12 unit tests in `methods/`; contract tests `api/tests/cep_*.rs` (8 files, 13 tests) and the live
journeys in `test/cep/`. `api` builds both native backends, so none of these tests were run on 2026-11-21 (see `api/README.md`, Tests). `test/cep/wave_b/` contracts were run that day: roots 10
passed, folder picker 2 passed, fs methods 11 passed and 2 failed on stale assertions
(`test/cep/wave_b/README.md`).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| Two stale assertions in `test/cep/wave_b/fs_methods_contract.rs` | the suite is red | see `test/cep/wave_b/README.md` |
