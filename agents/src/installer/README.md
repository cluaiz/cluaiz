<!-- name: agents/src/installer
description: Installing, updating and removing tools from the Cluaiz Tools registry: the plan, safe fetch and unpack, placement with rollback, permission answers. -->

# Installing tools (`agents/src/installer/`)

Installing tools (skills, plugins, MCP servers) from the Cluaiz Tools registry: the plan before anything is
downloaded (the tool, its dependencies and the permissions each asks for, decided by the user's agent mode),
fetching and unpacking packages safely, putting them in place with a way back, recording the permission
answers, removing tools and clearing their caches, and preparing a tool's runtime (a Python virtual
environment, npm packages). `cluaiz <type> install|remove|cache`, CEP `tools.install` / `tools.uninstall` /
`tools.clear_cache` and the agent use it.

![Installing a tool: the request, a plan, questions the user's mode leaves open, fetch, stage and place with checked paths, then permissions](../../../docs/assets/engine/tool-install.png)

## At a glance

- **Platform Support:** Windows, Linux, macOS. A plugin's native binary is `.dll`, `.so` or
  `.dylib` by OS; WebAssembly plugins are `.wasm` everywhere.
- **Reusability Level:** Internal to `cluaiz-agents`.
- **Rules it implements:** cluaiz-tools
  [package spec](https://github.com/cluaiz/cluaiz-tools/blob/main/docs/package-spec.md)
  (Dependencies, Permissions); the Engine side is in
  [docs/engine/tools.md](../../../docs/engine/tools.md).

## How it works

```mermaid
flowchart TD
    ASK["install request<br/>(type, id, yes, no_recommended)"]
    PLAN["tools_client.rs · plan_install<br/>+ plan.rs decide_tool / decide_permission"]
    Q{"questions left?"}
    USER["the person<br/>(terminal or App)"]
    INST["install_with_plan<br/>dependencies first"]
    FETCH["registry.json → package.json → files<br/>fetch_json, 30 s connect, 60 s stall"]
    STAGE["unpack_bundle into a staging folder<br/>paths checked, no .. or roots"]
    PLACE["move into tools/&lt;type&gt;/&lt;id&gt;<br/>old version kept until the new one is in"]
    PERM["permissions::set<br/>config/tool_permissions.json"]
    ENV["runtime_env.rs<br/>venv / npm when first used"]

    ASK --> PLAN --> Q
    Q -->|"yes"| USER --> INST
    Q -->|"no"| INST
    INST --> FETCH --> STAGE --> PLACE --> PERM
    PLACE -.->|"later, on load"| ENV
```

## Interface
- **`plan.rs`:** `Need` (`Required`, `Recommended`, `Optional`; absent = required), `Choice`
  (`Install`, `Ask`, `Suggest`, `Installed`), `PermissionChoice` (`On`, `Off`, `Ask`),
  `mode_of`, `decide_tool`, `decide_permission`, `PlannedTool`, `PlannedPermission`,
  `InstallPlan` (`resolve`, `describe`, `has_questions`), `Approved` (`all`, `from_json`),
  `Resolved`, `dependencies(manifest)`, `plan_permissions`.
- **`tools_client.rs`:** `ToolsInstaller::{install_component, plan_install, install_with_plan,
  remove_component, is_installed, is_valid_component_id, list_installed_components,
  list_component_cache, …}`, `CacheClearReport`.
- **`http_mcp.rs`:** `cluaiz mcp add <name> --url <url>`: writes the `package.json` of an MCP server that is an address and not a program.
- **`runtime_env.rs`:** `RuntimeEnvironmentManager::{venvs_dir, tool_venv_dir, detect_runtime,
  is_environment_ready, provision_environment}`, `RuntimeType` (`Python`, `Node`, `Native`,
  `PureSkill`), `EnvironmentStatus`.
- **Export Type:** Public Rust API of `cluaiz-agents`.
- **Dependencies:** `reqwest`, `zip`, `serde_json`, `tokio`, `crate::permissions`,
  `crate::registry`; `uv` or `python` / `python3` and `npm` on the machine for runtimes.

## Files
- `plan.rs`:
  - **Logic:** The decisions, as tables:
    - A dependency: `optional` is only suggested; in `full_access` everything else is installed;
      in `sandboxed` a `required` one is installed unless it asks for a sensitive permission;
      the rest is asked.
    - A permission: a sensitive one is always asked; in `strict` every one is asked; otherwise
      its default applies without asking.
    - Any mode name other than `full_access` / `strict` counts as `sandboxed`.
  - **Flow:** `InstallPlan::resolve(&Approved)` turns the plan and the answers into what to
    install; a required dependency that is not approved makes it fail before any download.
- `tools_client.rs`:
  - **Logic:** `plan_install` reads the tool's `package.json` from the registry, walks its `dependencies` (dependencies first) and plans each.
    `install_with_plan` installs what was allowed, then records the permission answers
    (`permissions::set`) and returns lines for the person: installed, permissions, skipped,
    suggested. `install_component` is the no-questions form: every question counts as no, and a
    required dependency that would need asking stops it with a hint to use `--yes`.
  - **Flow (one package):** `fetch_json` (says whether the server was unreachable, refused or
    sent something that is not JSON) → the files the version lists, each path checked to be
    inside the package (no root, no drive, no `..`) → `unpack_bundle` into a staging folder
    (the native binary named `<id>.dll|.so|.dylib|.wasm`) → the staged folder replaces
    `tools/<type>/<id>`; an existing version is moved aside first and restored if the new one
    cannot be put in place.
  - **Registry URL (`registry_url`):** `manifest_url` under `web.tools` (or `tools`; `hub` is
    the old name) in the Cluaiz config folder's `package.json`, else the official
    `https://raw.githubusercontent.com/cluaiz/cluaiz-tools/main/registry.json`. Only the config
    folder counts: a `package.json` in the folder a command runs in never chooses where tools
    come from. The install banner prints the URL in use.
  - **Remove:** moves the tool's folder into the bin of the system or deletes it (`cluaiz_core::delete`), and forgets its permission choices
    (`permissions::forget`).
  - **Cache:** each tool's `.cache` folder; clearing with `all` removes every cached file,
    otherwise only temporary ones (`temp_*`, `*.tmp`). The installed tool is never removed.
  - **Why:** `is_valid_component_id` allows one plain folder name only, so an id can never point
    at its category folder or outside it.
- `runtime_env.rs`:
  - **Logic:** `detect_runtime`: `requirements.txt` / `pyproject.toml` / `setup.py` → Python;
    `package.json` → Node; a `.dll/.so/.dylib/.wasm/.exe` → Native; otherwise a pure skill.
    Python tools get their own virtual environment in `~/.cluaiz/venvs/<tool id>/` (`uv venv`,
    else `python -m venv`); Node tools get their npm packages in their own folder, only when the
    manifest lists npm packages (Cluaiz's own `dependencies` objects are not npm's).
  - **Flow:** Prepared when a tool is first loaded (`lib.rs`), not during the install.
  - **Why:** Packages stay out of the user's own Python and Node.

## Failure and recovery
- **Registry unreachable / refused / not JSON:** the error says which; nothing is installed.
- **Download stalls:** abandoned after 60 s without bytes; connect waits up to 30 s.
- **A file path that leaves the package:** refused before unpacking.
- **New version cannot be put in place:** the old version is restored.
- **A dependency fails:** the tool stays installed and the dependency is named in the result.
- **Required dependency not approved:** the install stops before any download.
- **No `uv` or `python`:** the tool's environment is not ready; loading it reports why.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| The install plan is built and shown before anything is installed | the user sees the tool, its dependencies (`required`, `recommended`, `optional`) and permissions first; a refused required tool installs nothing (test below) | install, then ask |
| Ids are one plain folder name (`is_valid_component_id`) | an id can never point outside the tools folder | accept paths |
| Tool runtimes in their own environments (`uv`, local Node) | packages stay out of the user's own Python and Node | install into the user's interpreters |

## Tested

10 unit tests: `the_mode_table`, `permissions_by_mode`, `answers_decide_what_is_installed`,
`a_refused_required_tool_installs_nothing`, `dependencies_are_read_with_need_and_info`,
`test_detect_pure_skill`, `test_detect_node_runtime`, `test_detect_native_runtime`,
`a_plugin_needs_a_program`, `listed_files_are_found_once_and_stay_inside`. Part of `cargo test -p cluaiz-agents`: 161 passed, 1 ignored on 2026-11-21 (Windows 11).

Real installs from the registry: run 72 (Linux release) installs the math plugin and the filesystem MCP
with `cluaiz plugin install` and `cluaiz mcp install` (`test/benchmarks/release-and-platforms.md`).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| No test downloads a real package from the registry | the download, checksum and unpack path is covered only by machine runs | a contract test against a local registry fixture |
