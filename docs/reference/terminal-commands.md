<!-- name: CLI and matching API methods
description: What each cluaiz command does and the API method that does the same over HTTP. -->

# Cluaiz CLI Reference

What each `cluaiz` command does, and the API method that does the same thing over HTTP.
`cluaiz --help` and `cluaiz <command> --help` list every flag. `cluaiz help all` lists every
command and subcommand at once; `cluaiz help <command> all` lists one command's.

---

## Chat and agent

### `cluaiz` (no command)
* In a terminal, with a default chat model set: opens the agent in the current folder.
  Otherwise prints the help.

### `cluaiz agent ["task"]`
* Coding agent in this folder: reads, searches and edits files and runs commands, asking before
  changes. Reads the project's `AGENTS.md` and `.agents/` files. See [agent](../cmd/agent.md).
* Uses a running `cluaiz serve`, so the model is loaded once; without one, or with `--local`, it loads the model in
  this process.

### `cluaiz run [model] ["prompt"]`
* Chat in the terminal, or answer one prompt and exit. See [chat](../cmd/chat.md).
* `model` is an installed id, a `.gguf` path, or an id to download first. If the model is
  missing, `run` downloads it, then loads it.
* llama.cpp-style flags work: `-c`, `-ngl`, `-fa`, and more.
* API: `POST /v1/chat/completions` (OpenAI), or `/api/chat` (Ollama).

---

## Models

> [!IMPORTANT]
> - `run` downloads a missing model and then loads it.
> - `pull` only downloads and registers it.
> - `rm` deletes the model's files from disk.

### `cluaiz pull <model>`
* Downloads a model (Hugging Face or the Cluaiz catalog) into `~/.cluaiz/models/` and registers
  it. In a terminal it asks which variant when a repository has several, then asks to go on.
* No questions (Q4_K_M, else the smallest variant; no confirmation) when `CLUAIZ_NONINTERACTIVE` is set or
  stdin is not a terminal (scripts, CI, pipes). To pick files by hand, use `cluaiz run <model> --all`
  (it needs a terminal).
* API: CEP `models.download`, or `POST /api/pull` for Ollama clients.

### `cluaiz list` (`ls`)
* Installed models; `*` marks the default chat model.
* API: CEP `models.list`; `GET /v1/models`, `GET /api/tags`.

### `cluaiz show <model>`
* GGUF details, thinking tags, and the plan the model would get on this machine.
* API: CEP `models.inspect`, `system.plan`.

### `cluaiz rm <model>`
* Deletes a model's folder and its registry entry.
* API: CEP `models.delete`.

### `cluaiz model set-chat <id>` / `cluaiz model set-vector <id>`
* Sets the default chat model or embedding model in `permission.json`. `/v1/embeddings` and
  `cluaiz ingest` use the embedding model when a request names none.

### `cluaiz ps`
* The model the running server has loaded.
* API: CEP `system.ps`.

---

## Server

### `cluaiz serve`
* Starts the HTTP API on the host and port in `permission.json` (default port 8000).
* Routes: `/v1/chat/completions`, `/api/chat`, `/api/generate`, `/api/embed`, `/v1/embeddings`, `/v1/audio/speech`,
  `/v1/audio/transcriptions`, `/v1/ingest`, `/v1/models`, `/api/tags`, `/api/pull`, `/api/show`, `/api/ps`,
  `/api/version`, `/api/delete`, `/health`,
  CEP `POST /v1/cep` and MCP `/mcp`. See [API](../api/README.md).
* `--native-endpoint <pipe>`: a local pipe or socket instead of a TCP port.
* Engine logs go to the console at `info`. A quieter console: `CLUAIZ_LOG_LEVEL=warn` (or `off`, `error`,
  `info`, `debug`, `trace`); the log file keeps its level. `-v` / `-vv` override it.

### `cluaiz mcp-server`
* MCP over stdio for MCP clients (`"command": "cluaiz", "args": ["mcp-server"]`), backed by the
  running server's `/mcp`. Read-only methods only.

### `cluaiz token session|show|create|list|remove`
* `session` prints the owner session token (new on every Engine start); the others manage API keys (at most `auth.max_api_keys`, default 5).
* API: CEP `tokens.create`, `tokens.list`, `tokens.revoke`.

### `cluaiz security alerts`
* What the Engine noticed about API keys, newest first: a limit hit, a burst of wrong keys, a new address, a key
  that expires soon. `--unread` shows only new ones, `--mark-read` marks them read.
* API: CEP `security.alerts`, `security.alerts_read`.

### `cluaiz provider add|list|models|test|remove`
* Model providers (services with an OpenAI-compatible API) in providers.json. Their models are used as
  `<provider>/<model>` in `run`, `agent -m`, `/v1/chat/completions`, `/v1/embeddings` and
  `/v1/audio/*`. See
  [Model providers](../engine/providers.md).
* API: CEP `providers.set`, `providers.list`, `providers.models`, `providers.test`, `providers.delete`.

### `cluaiz permission [name value]`
* Without arguments: shows the values. With a name: changes one (`telemetry`, `lazy-load`,
  `port`, …). See [permission.json](../engine/permission.md).
* API: CEP `config.get` / `config.set` with `section: "engine"`.

---

## This machine

### `cluaiz status`
* The hardware the planner sees: CPU, RAM, GPUs and their free memory.
* API: CEP `system.info`.

### `cluaiz calibrate`
* Runs the hardware probe again (after a hardware or driver change) and saves
  `hardware_profile.json`. See [hardware profile](../engine/system_control.md).

### `cluaiz bench <model>`
* Prompt and generation speed, like llama-bench (pp512, tg128). Runs locally.
* `--placements` tests every placement that fits (full GPU, split, CPU only); the planner then
  loads the fastest one. See [measured speed](../engine/llm_optimization.md#measured-speed).
* `--mtp-compare` measures MTP speculative decoding off, on and auto (`optimization.mtp`) for models with MTP layers: it answers a
  few prompts (code, chat, a JSON list, a long text) greedily on the same placement and prints
  generation speed per mode, the share of guesses kept and whether the text changed; the off and on speeds are stored, and Auto then turns MTP on or off for that model and placement. `--prompts <file>` uses
  your own prompts (a JSON list of `{"name", "text", "max_tokens"}`).

---

## Tools

Skills, plugins and MCP servers share one command shape. Aliases: `i` (install), `ls` (list),
`rm` (remove).

| Command | What it does | API |
|---|---|---|
| `cluaiz skill\|plugin\|mcp install <name>` | Download and install from the Cluaiz Tools registry | `tools.install` |
| `cluaiz skill\|plugin\|mcp list` | Installed ones | `tools.list` |
| `cluaiz skill\|plugin\|mcp remove <name>` | Remove one | `tools.uninstall` |
| `cluaiz skill\|plugin\|mcp cache …` | Cached files of a tool | `tools.cache`, `tools.clear_cache` |
| `cluaiz skill\|plugin\|mcp config <name>` | View or change a tool's settings | `tools.get_settings`, `tools.set_settings` |
| `cluaiz skill\|plugin\|mcp permission <name> [permission] [on\|off]` | Show a tool's permissions, or switch one on or off | `tools.get_settings`, `tools.set_settings` (`permissions`) |

* **Skills** are instructions (`SKILL.md`) the model loads when it needs them.
* **Plugins** are programs. A WebAssembly (`.wasm`) plugin runs inside the Engine with an instruction and a memory limit, no files and no programs; its only network is `cluaiz.http_fetch` to the https hosts it declares. Any other plugin runs as a child process inside the OS sandbox (`os_sandbox`): your home folder and secrets are hidden and its own folder is read-only. On Windows, `auto` mode does not confine it; `required` does ([How a plugin runs](../../agents/src/plugins/README.md)). Install only plugins you trust.
* **MCP servers** run over stdio and are started only when the model loads them.
* A tool's program (an MCP server, a plugin that is not WebAssembly, a skill's script) starts
  with only the system variables a program needs, plus the values the tool names in its `env`.
  Your provider keys and other tools' values are not passed to it. See
  [Tools: permissions and environment](../engine/tools.md).

---

## Documents and storage

### `cluaiz ingest <file>`
* Reads a document (PDF, DOCX, DOC, text, code) or an image and prints the text chunks. If an
  embedding model is set (`cluaiz model set-vector`), it also makes the vectors. Nothing is
  stored.
* API: `POST /v1/ingest`.

### `cluaiz storage temp-status|temp-clean`
* Temporary media of the running server: how much is used, or delete it all.
* API: CEP `storage.status`, `storage.clean`.

### `cluaiz restore <file>`
* Puts a backup zip made by CEP `system.backup` back into this Cluaiz home. The server must be stopped.

---

## Automation

### `cluaiz automation …`
Automations are files of steps that start on a trigger (a time, a folder, a webhook, an event) or by
hand. See the [Automation guide](../automation/guide.md) and the
[Automation reference](automation.md).

| Command | What it does | API |
|---|---|---|
| `cluaiz automation list` | The automations of the current project, with their last run | `automations.list` |
| `cluaiz automation validate <file>` | Check an automation file (`.json`, `.yaml`) without saving it | `automations.validate` |
| `cluaiz automation save <file>` | Save an automation file; you confirm the permissions it needs | `automations.save` |
| `cluaiz automation run <name>` | Run a saved automation and wait for it | `automations.run` |
| `cluaiz automation rerun <run-id> --from <step>` | Run a failed run again from one step; the steps before it are not run again | `automations.rerun_from` |
| `cluaiz automation logs <name>` (`--run <id>`) | The last runs of an automation, or one run's steps | `automations.runs`, `automations.run_get` |
| `cluaiz automation enable\|disable <name>` | Turn an automation's triggers on or off; a disabled automation can still be run by hand | `automations.enable`, `automations.disable` |
| `cluaiz automation remove <name>` | Remove an automation and its runs | `automations.delete` |
| `cluaiz automation draft "<request>"` | A model writes an automation from a description; it is checked and tested, not saved | `automations.draft` |
| `cluaiz automation explain <automation>` | An automation in plain words (a saved automation's name, or an automation file) | `automations.explain` |
| `cluaiz automation fix <run-id>` | A model reads a failed run and proposes a corrected automation; nothing is saved | `automations.fix` |
| `cluaiz automation nodes [query]` | What steps can use here: installed tools and methods | `automations.nodes` |

---

## Settings

### `cluaiz config list|get|set|reset|path`
* `settings.json`. `set` accepts `auto` or `null` for the automatic value; `reset` backs the
  file up first. See [engine configuration](engine-configuration.md).
* API: CEP `config.get` / `config.set` (sections `gguf`, `onnx`, `optimization`, `context`,
  `storage`, `kv`, `engine`, `embeddings`, `serving`, `voice`, `auth`, `ops`, `artifacts`, `delete`, `agent_files`).

---

## Update and remove

### `cluaiz self update`
* **Usage:** `cluaiz self update [--check] [--to <version>]`
* Updates to the newest release (pre-releases included, as the installers do). `--check` only
  says whether one is out; `--to 0.1.2` installs that release, an older one too.
* It downloads that release's own installer (`install.ps1` / `install.sh` from the release tag)
  and runs it into the folder this `cluaiz` runs from, so the GPU pack is chosen and every file is
  checked against `SHA256SUMS.txt` as on a first install. Models and settings stay.
* Only changed packs are downloaded: `packs/<pack>.txt` in the install folder records each pack's
  SHA-256, its release (`since`) and its files; a pack with the same SHA-256 whose files are all
  there is kept. `CLUAIZ_REINSTALL=1` downloads every pack again.
* On Windows the installer opens in its own window after the command exits, because a running
  `cluaiz.exe` and its DLLs are locked.
* It stops when a Cluaiz server (the App or `cluaiz serve`) is running, and it refuses a
  development build (one inside a Cargo workspace).
* API: CEP `system.update_check` (the check only; there is no update method in the API).

### `cluaiz self uninstall`
* **Usage:** `cluaiz self uninstall [--keep-models] [-y]`
* Shows what goes (the Cluaiz home `~/.cluaiz` or `CLUAIZ_HOME`, with the size of the models, and
  the program folder) and asks first. `-y` does not ask; without a terminal `-y` is required.
* Removes the PATH entry the installer added (Windows: the user PATH; Linux and macOS: the
  installer's `# Cluaiz` block in `.bashrc`, `.zshrc` and `.profile`, only when the line is
  unchanged), then the files. `--keep-models` keeps `models/` and the model list.
* A running Cluaiz server must be stopped first. The Cluaiz App is a separate program and is not
  removed.
* API: none, on purpose: a remote caller must not be able to delete the Engine.

---

## Development

### `cluaiz dev-sync`
* Copies development builds (core, drivers) into `~/.cluaiz`. For Engine developers only, so it
  is not shown in `cluaiz --help`.
* `cluaiz dev-sync core`: the release `cluaiz` executable and its llama / ggml libraries, plus the
  repository's `.cluaiz/brain` and `.cluaiz/skills`. `driver <name>`: one ONNX / GPU runtime
  library. `all` (the default): both. `--profile debug` copies the debug build.
* Run it from the repository with the new build: `target\release\cluaiz.exe dev-sync core`. Stop
  any server that runs the installed `cluaiz` first.
