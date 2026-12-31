<!-- name: cmd/src/cli
description: Handlers of the cluaiz subcommands other than chat and agent: one file per command or shared piece. -->

# CLI subcommands (`cmd/src/cli/`)

The handlers of the `cluaiz` subcommands other than the chat and the agent (those live in
[`../chat/`](../chat/) and [`../agent/`](../agent/)). `lib.rs` parses the command line with clap and calls
one `execute` / `handle_*` function here. Each file owns one command or one piece shared by several (load
flags, dotted keys, talking to a running server). The commands reuse the same code the API uses (model
resolution, settings merge, the download flow, providers, CEP methods), so the terminal and the API behave the
same.

![cluaiz pull: model id, resolve, plan the files, download with resume, check, registry, cluaiz list](../../../docs/assets/get-started/model-download.png)

## At a glance

- **Platform Support:** Windows, Linux, macOS. `self update` runs `install.ps1` on Windows and
  `install.sh` elsewhere.
- **Reusability Level:** Terminal front end of the Engine; nothing here is used by the server.
- **User reference:** [docs/reference/terminal-commands.md](../../../docs/reference/terminal-commands.md),
  [docs/cmd/commands_reference.md](../../../docs/cmd/commands_reference.md).

## How it works

```mermaid
flowchart LR
    MAIN["lib.rs<br/>clap Cli / Commands"]
    HELP["help.rs<br/>banner, groups, help all"]
    LOCAL["Local commands<br/>list · show · rm · status · bench · config · ingest"]
    DL["pull.rs → install.rs<br/>resolve, ask, download"]
    RUN["run.rs<br/>→ ../chat"]
    SRV["server.rs<br/>port + session token"]
    REMOTE["Server commands<br/>ps · automation · mcp-server · storage"]
    TOOLS["component.rs · component_config.rs<br/>skill / plugin / mcp"]
    PROV["provider.rs<br/>providers.json"]
    SELF["self_cmd.rs<br/>update · uninstall"]
    ENGINE["Engine crates<br/>cluaiz_models · cluaiz_core · cluaiz_agents · cluaiz_api::providers"]
    SERVE["running cluaiz serve<br/>/v1/cep · /mcp"]

    MAIN --> HELP
    MAIN --> LOCAL --> ENGINE
    MAIN --> DL --> ENGINE
    MAIN --> RUN
    RUN -->|"not installed"| DL
    MAIN --> TOOLS --> ENGINE
    MAIN --> PROV --> ENGINE
    MAIN --> SELF
    MAIN --> REMOTE --> SRV --> SERVE
```

## Interface
- **Entry points** (called from `lib.rs`): `run::execute(RunArgs, verbose)`,
  `pull::execute`, `list::execute`, `show::execute`, `rm::execute`, `status::execute`,
  `bench::execute`, `config_cmd::execute`, `ingest::execute(path)`,
  `component::execute(type, ComponentCommand)`, `provider::execute`, `automation::execute`,
  `mcp_server::run`, `ps::execute`, `storage::handle_storage_command(StorageCli)`,
  `self_cmd::execute`, `help::print` / `help::print_all::<Cli>(path)`.
- **Shared pieces:** `args.rs` (`LoadArgs`, `SampleArgs`, `ThinkArgs`, `GpuLayers`,
  `normalize_llama_flags`; load flags → `LlamaLoadParams`),
  `keys.rs` (dotted keys over JSON), `models.rs` (a name → a weight file), `server.rs`
  (requests to a running server: `base_url`, `request`, `request_with_timeout`, `cep`,
  `cep_reply`).
- **Export Type:** Private to the `cmd` binary.
- **Dependencies:** `clap`, `color_eyre`, `colored`, `reqwest`, `tokio`, `cluaiz_models`,
  `cluaiz_core`, `cluaiz_plan`, `cluaiz_agents`, `cluaiz_api::providers`, `cluaiz_security`.

## Files
- `mod.rs`: declares the files.
- `help.rs`:
  - **Logic:** The banner and the commands in groups, with clap's own descriptions so they never
    drift from `<command> --help`. `print_all` walks `get_subcommands` to the full depth,
    leaving out hidden commands (`dev-sync`) and `help`; `usage` writes `<command>`,
    `[ARG]...`, required options and `[options]`.
- `args.rs`: flags shared by `run`, `bench` and `show`, named like llama.cpp's tools (`-c`,
  `--n-gpu-layers`, `--cache-type-k`, `--temp`, `--think`, `--reasoning-effort`…). Load flags
  become the same `LlamaLoadParams` an API request's `llama` object becomes.
- `run.rs`: `RunArgs` and `execute`. A model that is not installed is downloaded first
  (`install.rs`); a repository whose variant is installed runs that variant; a
  `<provider>/<model>` goes to the provider. With `cluaiz serve` running, the chat goes through
  the server unless `--local`.
- `pull.rs` + `install.rs`:
  - **Logic:** The download flow shared by `pull` and `run`: `cluaiz_models::resolve` (shared
    with the API), what will be downloaded, the variant prompt, the `--all` file picker, then
    `ModelDownloader::install`. Ends with the command to run the model.
- `list.rs`, `show.rs`, `rm.rs`, `models.rs`: installed models from the registry; `show` reads
  the GGUF and prints the plan the model would get now (nothing is loaded; `-v` adds every key
  and the planner banner); `rm` deletes the folder and the registry entry; `models.rs` maps a
  name to a weight file (path or installed id, the API's lookup); `bench`, `show` and the chat
  commands also take the repository name `pull` takes (`owner/repo`, `owner/repo:QUANT`), read
  from the registry.
- `status.rs`: the hardware the planner sees, with live free memory.
- `bench.rs`: llama-bench's test on the Engine: `pp N` and `tg N`, repeated, mean ± standard
  deviation; speeds are kept per placement (`cluaiz_plan::speed`), and `--placements` tests every
  placement so the planner then loads the fastest.
- `bench_mtp.rs`: `cluaiz bench <model> --mtp-compare`: MTP off and on through the normal chat path on real prompts (`cmd/src/cli/data/bench_mtp_prompts.json`), greedy, same placement; generation and prompt speed per answer, the share of guesses kept, the VRAM of each load, and whether the text matches. Why not llama-bench `tg`: it generates from random tokens, where the model's guesses mean nothing. Results: runs 22-25 in [`test/benchmarks/mtp.md`](../../../test/benchmarks/mtp.md).
- `config_cmd.rs` + `keys.rs`: `config list|get|set|reset|path` on `settings.json` with the same
  merge rules as the API (`OptimizationControl::merged_with`); `set` takes `auto`/`null` for the
  automatic value; `reset` backs the file up first.
- `ingest.rs`: reads a document or an image with the shared document service and prints its
  chunks; with an embedding model set, also makes vectors. Nothing is stored. Text chunks go through
  `cluaiz_api::handlers::embeddings::embed_texts`, the same GGUF / ONNX owners as `/v1/embeddings`;
  image vectors need an ONNX image embedding model.
- `component.rs`:
  - **Logic:** `skill|plugin|mcp install|list|remove|cache|permission`; `mcp add <name> --url <url>
    [--header "Name: value"]` (`add_http_mcp`) writes an HTTP server's package through
    `ToolsInstaller::add_http_mcp` (no download; `list` shows the url). `planned_install` builds
    the install plan (`cluaiz_agents::installer::plan`), shows it, asks what the user's mode
    leaves open (`--yes` answers yes; no terminal: no), then installs. `permission_command`
    lists a tool's permissions or switches one (`cluaiz_agents::permissions::set`).
- `component_config.rs`: `<type> config <id> [key] [value]`: the settings a component's manifest
  declares, asking for missing values; values the tool names in `env` are saved for it, never
  printed.
- `provider.rs`: `provider add|list|models|test|remove` on providers.json; keys from an env var,
  stdin or the file; `test` sends one short request of the model's kind
  (`cluaiz_api::providers::test`).
- `automation.rs`: `cluaiz automation …` through the running server's `automations.*` methods (Automation runs in
  the server). `save` and `enable` ask before allowing an automation's permissions; the answer drops a leading byte
  order mark, because Windows PowerShell 5.1 sends one before a piped `y` (run 88).
- `server.rs`: requests to a running `cluaiz serve`: the server's port rule and the session token
  the server writes for local clients.
- `ps.rs`: the model a running server has loaded.
- `mcp_server.rs`: `cluaiz mcp-server`: stdin lines → the running Engine's `/mcp`, replies →
  stdout; logs only on stderr (the MCP stdio transport needs a clean stdout).
- `storage.rs`: `storage temp-status|temp-clean` (temporary media of the server).
- `token.rs`: `token session|show|create|list|remove` (`session` prints the owner session token from `session.token`, new on every Engine start, so a local client such as the App in a browser can connect while `api_auth.required` is on) (API keys in `permission.json`; a hashed key shows only its hint, `auth.key_storage` decides how `create` stores a key) and `security alerts [--unread] [--mark-read]` (reads the Engine's `security-alerts.json`; the Engine owns the record, the CLI only shows it). Moved out of `lib.rs` to keep that file under 800 lines.
- `restore.rs`: `cluaiz restore <file>`: a backup of CEP `system.backup` back into this home; refuses while this home's `/health` answers; what the home held moves aside first (`cluaiz_agents::memory::backup::restore`).
- `self_cmd.rs`: `self update` runs the release's own installer from its tag (picks the GPU pack,
  checks every file; models and settings stay); `self uninstall` removes the Cluaiz home, the
  program folder and the PATH entry (`--keep-models`, `-y`).

## Failure and recovery
- **No server running** for `ps`, `automation`, `mcp-server`, `storage`: the request fails with
  `<method> at <url> failed: …` (`server.rs`); a CEP error comes back as
  `<method>: <message> (code N)`. Nothing is changed.
- **Model not found:** `run` offers to download it; `show`/`rm` fail with the id.
- **Download interrupted:** the next `pull` resumes from the `.part` files.
- **No terminal:** every question counts as no (installs, downloads), unless `--yes` or
  `CLUAIZ_NONINTERACTIVE`.
- **Bad config key or value:** `config set` names the key and leaves the file unchanged.
- **Install plan refused:** a required dependency not approved stops the install before
  anything is downloaded.
- **Self update fails:** the installer's own checks stop it; the installed version stays.

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| `pull.rs`: The download flow shared by `pull` and `run` | No questions when `CLUAIZ_NONINTERACTIVE` is set or stdin is not a terminal. | not recorded |
