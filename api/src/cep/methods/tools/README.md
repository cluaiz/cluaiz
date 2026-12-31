<!-- name: api/src/cep/methods/tools
description: The CEP methods that control skills, plugins, MCP servers and components on top of the existing tool system. -->

# CEP tool controls (`api/src/cep/methods/tools/`)

The CEP methods that list, install, remove and configure tools (skills, plugins, MCP servers). They are thin adapters over the existing tool system in `agents/`.

P3.6 moves skill/plugin/MCP and component controls to thirteen typed CEP methods. This is an API cutover using
the existing tool system.

## At a glance

- **Entry:** `../tools.rs::register`; the parent registry already includes this group. HTTP, native and MCP frontends share that registry.
- **Dependencies:** existing `ToolsEngine`, `ToolsInstaller`, tool registry, matcher, cached function discovery, CEP tasks and canonical path resolver.
- **Ownership:** Wave B owns these adapters. CEP core, the MCP frontend and native ABI remain separate Wave A work.

```mermaid
flowchart LR
    C["CEP request"] --> R["Typed params and scope checks"]
    R --> V["Kind, name and canonical package checks"]
    V --> D["Existing registry and matcher"]
    V --> F["Package files and cache"]
    V --> L["Existing installer and executor"]
    L --> T["Install task and actual result"]
    D --> O["Domain result or typed error"]
    F --> O
    T --> O
```

## Modules and flow

- **`common.rs`:** allowed kinds and the protocol's lowercase 1–64-byte ID rule; existing component resolution; one roots decision per authorized package; relative assets stay in that package, including through symlinks. Blocking registry/file work leaves the async executor thread.
- **`catalog.rs`:** existing registry/matcher output and known function schemas, with no server startup during listing. Validate a settings patch before modifying one registry snapshot and saving once. Disabling MCP also stops its retained server.
- **`database.rs`:** the exact approval of a call to a database write connector.
- **`files.rs`:** package-specific flat tree, UTF-8 reads, fixed main-file writes and OS editor requests. Iteration avoids recursive stack growth, skips symlinks, reports partial results, and caps returned entries. Cache counts use actual immediate `.cache` files.
- **`lifecycle.rs`:** reuses installer/uninstaller/cache clearer/unified executor. `tools.call` `settings` gives values for that call only; each name must be one the tool declares in its `env` (else `-32602`), and the call runs inside `tool_env::for_call`. A plain skill must have its actual instruction file, preventing the executor's old missing-skill fallback text from becoming a successful result here.
- **`../tools.rs`:** names/scopes/examples and export policy. Settings and file-write methods are not MCP tools. Opening an editor is owner-only. Execution requires exec scope; installation, mutation, removal and cache cleanup require write scope.

## Lifetime and errors

- **Install:** return a CEP task, then expose the installer's real final outcome through `tasks.result`, with installing/installed events. Client disconnection does not own the task lifetime.
- **Cancellation:** check before/after installation. The existing installer has no mid-download rollback/cancel API; cancellation does not promise an in-progress install was undone. Listing reflects actual installed state afterwards.
- **Paths:** package asset reads/writes cannot leave the selected package. Installer actions use its primary category directory. All-kind cache operations authorize the common category root, then precheck every selected cache before invoking the existing clearer. These checks do not eliminate filesystem replacement races.
- **Errors:** invalid params, missing packages and real filesystem/registry/installer/executor errors propagate as typed errors. Inaccessible data is not returned as an empty successful result.
- **Editor:** fixed OS program and separate canonical file argument, without shell interpolation. `opened` means the editor process was started; it does not certify GUI rendering. The child is reaped without waiting on the request thread.
- **Limits:** no new sandbox, package format or extension runtime. Existing cache clearing is shallow; failure after some deletions is not transactional. Native plugin/MCP execution retains the existing engine's behavior.

## HTTP approval

For http-request writes, tools.call checks the plugin directory and requires
an approval bound to the call digest. The automation host already waits for that
decision and repeats the call with its approval ID. Chat requests a fresh
decision for each protected input. Read-only calls use ordinary dispatch.
Run cargo test -p cluaiz-agents --lib plugins::http for request shape and label checks.

### Owner connections

Select a registered personal project. For plugin http-request, send one
tools.set_settings patch.user_settings entry named connection:PROJECT_ID:orders.
Its value is a JSON string with origin (canonical HTTPS origin), kind
(bearer, basic with username:password, or api_key for X-API-Key), methods (an explicit list) and secret.
Send an empty string to remove it. tools.get_settings returns names and flags.
Use the same name as input.connection on tools.call. The active workspace
must match the ID. Chat also checks the session owner, organisation and project.
Keep keys out of tool input. The host asks for approval even for a connected GET.

## Verification

- Evidence is recorded in `test/cep/wave_b/README.md` and ignored local reports. The implementation itself does not certify runtime behavior.
- Acceptance uses a locally served registry/archive and a fresh home: task success/failure, installed listing, files/settings/cache/execution/removal, invalid names, escaping paths/symlinks, scope denial and retired routes.
- Native third-party plugins, retained MCP process execution, cancellation races, positive editor UI and other operating systems need separate appropriate runs. No such proof is implied by metadata fixtures.
