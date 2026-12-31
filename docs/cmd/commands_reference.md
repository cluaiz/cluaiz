<!-- name: cluaiz CLI command reference
description: Every cluaiz command and flag, with the agent's slash commands. -->

# cluaiz CLI, Command Reference

> Binary: `cluaiz`. Built from `cmd/`. `cluaiz <command> --help` lists every flag.
> What each command does in more detail: [terminal commands](../reference/terminal-commands.md).

---

## Core

| Command | Description |
|---------|-------------|
| `cluaiz` | In a terminal with a default chat model: the [agent](agent.md) in the current folder. Otherwise the help |
| `cluaiz --help`, `cluaiz -h`, `cluaiz help` | Every command in groups; `cluaiz <command> --help` (or `cluaiz help <command>`) for its flags |
| `cluaiz help all` | Every command and subcommand to the full depth, each with its arguments; `cluaiz help <command> all` for one command (`cluaiz help provider all`) |
| `cluaiz -v`, `-V`, `--version` | The version (`-v` with a command means verbose: engine logs on stderr, `-vv` debug) |

---

## Chat and agent

| Command | Flags / Args | Description |
|---------|-------------|-------------|
| `cluaiz run` | _(no args)_ | Chat with the default chat model |
| `cluaiz run <model-id>` | load / sampling / thinking flags | Chat with a model; downloads it first when it is not installed ([guide](chat.md)) |
| `cluaiz run <model-id> "prompt"` | `-p`, `-f`, `-i`, `-n` | Answer one prompt and exit (`-i`: keep chatting). Piped stdin is the prompt |
| `cluaiz agent` | `-m <model>`, `-C/--dir <path>`, `--ui auto\|plain\|tui` | Coding agent in the current folder (or `--dir`): reads, searches and edits files, runs commands |
| `cluaiz agent "task"` | `-p` | Do one task and exit. Piped stdin is the task |
| `cluaiz agent --yes` | `-y` | Allow every change and command without asking (destructive commands stay refused) |

Inside the agent: `/yes`, `/ask`, `/clear`, `/undo`, `/rewind`, `/bye` and `/?`. Tools, approvals and limits: [agent guide](agent.md).

```bash
cluaiz run gemma4:e2b
cluaiz run bonsai:8b "Summarise this in one line" < notes.txt
cluaiz agent
cluaiz agent -m qwen3 --dir ../website "find where the footer year is set and update it to 2026"
cat task.txt | cluaiz agent --yes
```

---

## Models

| Command | Description |
|---------|-------------|
| `cluaiz pull <model-id>` | Download and register a model (no questions when `CLUAIZ_NONINTERACTIVE` is set or stdin is not a terminal) |
| `cluaiz list` (`ls`) | Installed models; `*` = default chat model |
| `cluaiz show <model-id>` | GGUF details and the plan the model would get on this machine |
| `cluaiz rm <model-id>` | Delete a model and its registry entry |
| `cluaiz model set-chat <model-id>` | Default chat model (`permission.json`) |
| `cluaiz model set-vector <model-id>` | Default embedding model (`permission.json`), used by `/v1/embeddings` and `cluaiz ingest` |
| `cluaiz ps` | The model the running server has loaded |

```bash
cluaiz pull qwen3:8b
cluaiz pull unsloth/Qwen3.5-4B-GGUF
cluaiz show qwen3:8b
cluaiz rm gemma4:e2b
cluaiz model set-chat gemma4:e2b
```

---

## Server, permissions and tokens

| Command | Description |
|---------|-------------|
| `cluaiz serve` | Start the API on `http://<api_host>:<api_port>` (`--native-endpoint <pipe>`: a local pipe or socket instead) |
| `cluaiz mcp-server` | MCP over stdio for MCP clients; forwards to the running Engine's `/mcp` (read-only methods) |
| `cluaiz permission` | Show the `permission.json` values |
| `cluaiz permission port <number>` | API port |
| `cluaiz permission os-sandbox auto\|required\|off` | OS sandbox for agent commands and tools (`auto`: Linux and macOS confine, Windows does not; `required`: confine everywhere or refuse) |
| `cluaiz permission telemetry on\|off` | Usage details in chat responses |
| `cluaiz permission lazy-load on\|off` | Load the chat model on first use, or at server start |
| `cluaiz token session` | The owner session token (from `session.token`, new on every Engine start) |
| `cluaiz token show` (`--all`) | The first API key (`--all`: every key) and whether auth is on |
| `cluaiz token create` | New `sk-cluaiz-…` API key (at most `auth.max_api_keys`, default 5) for a new user; `--name <name>` names it, `--user <id>` makes it for a user that has a key |
| `cluaiz token list` (`ls`) | All API keys |
| `cluaiz token remove <token>` (`rm`) | Remove a key by its name, its position, its hint or the key itself |
| `cluaiz security alerts` (`--unread`, `--mark-read`) | What the Engine noticed about API keys: limits hit, wrong keys, new addresses, expiry |

```bash
cluaiz token create --name ci-bot
cluaiz token remove ci-bot
```

## Model providers

| Command | Description |
|---------|-------------|
| `cluaiz provider add <name> --url <base_url>` | Add or change a provider. `--key-env <VAR>`: the key's environment variable; `--key <key>` (or `-` for stdin): keep the key in providers.json; `--model <id>[=<context>]`: list a chat model; `--embedding`, `--tts`, `--stt <id>`: list a model of that kind; `--type anthropic`: the Anthropic Messages format at a URL the Engine does not know; `--auth bearer\|api-key\|x-api-key\|google\|aws\|azure\|none`: how the key is sent, when the URL does not tell |
| `cluaiz provider list` (`ls`) | The providers, where each key comes from, and their listed models |
| `cluaiz provider models <name> [filter]` | The models the provider offers, with their context size |
| `cluaiz provider test <name> [model]` (`--voice`) | One short request of the model's kind: the URL, the key and the model work |
| `cluaiz provider remove <name>` (`rm`) | Remove a provider |

A provider's model is used as `<provider>/<model>`: `cluaiz run myapi/model-name`, `cluaiz agent -m myapi/model-name`. See [Model providers](../engine/providers.md).

```bash
cluaiz provider add myapi --url https://api.example.com/v1 --key-env MYAPI_KEY
cluaiz provider test myapi model-name
```

---

## This machine

| Command | Flags | Description |
|---------|-------|-------------|
| `cluaiz status` | | The hardware the planner sees, and the GPU backend that loaded (`backend`) |
| `cluaiz calibrate` | | Re-scan the hardware (after a hardware or driver change) |
| `cluaiz bench <model-id>` | `-p`, `-n`, `-r`, `--placements`, `--mtp-compare`, `--prompts`, `-o md\|json`, load flags (`-c`, `--n-gpu-layers`, `--n-cpu-moe`, `--cache-type-k`…) | Prompt and generation speed (llama-bench: pp512, tg128); `--placements` tests every placement and the planner then loads the fastest; `--mtp-compare` compares MTP speculative decoding off, on and auto on real prompts and stores the result Auto uses |
| `cluaiz self update` | `--check`, `--to <version>` | Update to the newest release with that release's installer; models and settings stay |
| `cluaiz self uninstall` | `--keep-models`, `-y` | Remove Cluaiz: its home, its program folder and its PATH entry |

---

## Tools (skills, plugins, MCP)

| Command | Alias | Description |
|---------|-------|-------------|
| `cluaiz <type> install <id>` | `i` | Install from the Cluaiz Tools registry (`<type>` = `skill`, `plugin` or `mcp`) |
| `cluaiz mcp add <name> --url <url> [--header "Name: value"]` | | Add an MCP server by its address (Streamable HTTP); nothing is downloaded. `--header` can be repeated |
| `cluaiz <type> list` | `ls` | Installed components of that type |
| `cluaiz <type> remove <id>` | `rm` | Remove an installed component |
| `cluaiz <type> cache …` | | Cached files of a component |
| `cluaiz <type> config <id>` | | View or change a component's settings (asks for missing values) |
| `cluaiz <type> permission <id> [permission] [on\|off]` | | Show a component's permissions, or switch one on or off |

A WebAssembly (`.wasm`) plugin runs inside the Engine with an instruction and a memory limit, no files and no programs; its only network is `cluaiz.http_fetch` to the https hosts it declares. Any other plugin runs as a child process inside the OS sandbox (`os_sandbox`): your home folder and secrets are hidden and its own folder is read-only. On Windows, `auto` mode does not confine it; `required` does ([How a plugin runs](../../agents/src/plugins/README.md)).

An MCP server is reached in one of two ways, set in the `execution` block of the package's `package.json`:

* **Program (stdio):** `"execution": {"command": "npx", "args": ["-y", "some-mcp-server"]}`. The Engine starts it and keeps it running.
* **HTTP (Streamable HTTP):** `"execution": {"url": "https://example.com/mcp", "headers": {"Authorization": "Bearer ${EXAMPLE_TOKEN}"}}`. The Engine connects to the URL and opens a session. `${EXAMPLE_TOKEN}` is a setting the package declares in `env`; set it with `cluaiz mcp config <id>` so the token is not written in the package file. If `url` is set, `command` is not used. Servers that need OAuth, or that only speak the older HTTP+SSE transport, are not supported yet ([details](../../agents/src/mcp/README.md)).

To add an HTTP server without editing a file, give its address; the command writes that `package.json` for you. Write a secret as `${NAME}` in the header and save its value with `cluaiz mcp config`, so it is not stored in the package file:

```bash
cluaiz mcp add notes --url https://example.com/mcp --header "Authorization: Bearer ${EXAMPLE_TOKEN}"
cluaiz mcp config notes EXAMPLE_TOKEN
cluaiz mcp list
```

`cluaiz mcp list` shows the address of an HTTP server (never its headers). A name that is already installed is refused; remove it first.

```bash
cluaiz plugin install cluaiz-search
cluaiz plugin ls
cluaiz mcp rm sqlite-bridge
```

Before installing, the command shows a plan: the tool, the tools it depends on (`required`, `recommended` or `optional`), and the permissions each asks for. Your agent mode (`full_access`, `sandboxed`, `strict`) decides what is done without asking; the rest is asked in the terminal. `--yes` says yes to every question; `--no-recommended` leaves recommended dependencies out. Without a terminal, questions count as no; a required dependency that is not approved stops the install.

```bash
cluaiz skill install deep-research --yes
cluaiz plugin permission web-search              # list its permissions
cluaiz plugin permission web-search network off  # switch one off
```

A permission that is off is refused to a WebAssembly plugin (it answers `permission_off` with the command to turn it on); any other tool is asked about before each call.

A tool's program starts with only the system variables a program needs and the values the tool names in its `env`; your provider keys are not passed to it ([tools: permissions and environment](../engine/tools.md)).

---

## Documents, storage and settings

| Command | Description |
|---------|-------------|
| `cluaiz ingest <file-path>` | Read a document (PDF, DOCX, DOC, text, code) or image and print its chunks; with an embedding model set, also make vectors. Nothing is stored |
| `cluaiz storage temp-status\|temp-clean` | Temporary media of the running server: usage, or delete it all |
| `cluaiz restore <file>` | Put a backup made by CEP `system.backup` back into this Cluaiz home (stop the server first) |
| `cluaiz config list\|get\|set\|reset\|path` | `settings.json` ([engine configuration](../reference/engine-configuration.md)) |

```bash
cluaiz ingest ./document.pdf
cluaiz config get optimization.n_gpu_layers
cluaiz config set optimization.n_gpu_layers 20
cluaiz config set optimization.n_gpu_layers auto
```

---

## Automation

| Command | Description |
|---------|-------------|
| `cluaiz automation list` | The automations of the current project, with their last run |
| `cluaiz automation validate <file>` | Check an automation file (`.json`, `.yaml`) without saving it |
| `cluaiz automation save <file>` | Save an automation file; you confirm the permissions it needs |
| `cluaiz automation run <name>` | Run a saved automation and wait for it |
| `cluaiz automation rerun <run-id> --from <step>` | Run a failed run again from one step |
| `cluaiz automation logs <name>` (`--run <id>`) | The last runs of an automation, or one run's steps |
| `cluaiz automation enable\|disable <name>` | Turn an automation's triggers on or off |
| `cluaiz automation remove <name>` | Remove an automation and its runs |
| `cluaiz automation draft "<request>"` | A model writes an automation from a description; checked and tested, not saved |
| `cluaiz automation explain <automation>` | An automation in plain words |
| `cluaiz automation fix <run-id>` | A model proposes a corrected automation for a failed run; nothing is saved |
| `cluaiz automation nodes [query]` | What steps can use here: installed tools and methods |

The [Automation guide](../automation/guide.md) explains automations step by step.

---

## Development

These are not `cluaiz` commands. They run in the repository.

| Command | Description |
|---------|-------------|
| `cargo build --release -p cmd` | Build the `cluaiz` program |
| `cargo build --release -p cmd -p cluaiz-ffi` | Also build the C library |
| `cluaiz dev-sync [all\|core\|driver]` | Copy development builds (core, drivers) into `~/.cluaiz`. For Engine developers; not shown in the help |

---

## HTTP API (host and port are the owner's settings; default port `8000`)

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/v1/ingest` | Direct document/image extraction with optional selected-model processing |
| `POST` | `/v1/cep` | Engine control operations, as JSON-RPC 2.0 methods (`system.info`, `models.load`, `config.set`, `fs.*`, `sessions.*`, …). See [docs/api/cep](../api/cep/README.md) |
| `POST` | `/mcp` | The same methods for MCP clients (read-only) |
| `POST` | `/v1/chat/completions`, `/api/chat`, `/api/generate` | Chat, streaming: OpenAI's shape, and Ollama's on the `/api/` routes ([Coming from Ollama](../get-started/coming-from-ollama.md)) |
| `POST` | `/v1/embeddings` | Embeddings (OpenAI) |
| `POST` | `/v1/audio/speech`, `/v1/audio/transcriptions` | Text-to-speech and speech-to-text (OpenAI) |
| `GET` | `/v1/models`, `/api/tags` | Installed models (OpenAI / Ollama) |
| `POST` | `/api/show` | One installed model's details and GGUF header in Ollama's shape (CEP: `models.inspect`) |
| `POST` | `/api/embed` | Embeddings in Ollama's shape |
| `GET` | `/api/ps`, `/api/version` | The loaded model, the version (Ollama) |
| `DELETE` | `/api/delete` | Removes an installed model (Ollama; CEP: `models.delete`) |
| `POST` | `/api/pull` | Ollama pull: downloads and registers a model, as `cluaiz pull` does (CEP: `models.download`) |
| any | `/v1/hooks/{automation}` | Webhooks that start an automation; the trigger's secret is checked |
| `GET` | `/metrics` | Prometheus counters, when `ops.metrics_enabled` is on |
| `GET` | `/health` | Health check, always open |

```bash
curl -X POST http://localhost:8000/v1/cep -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"system.info","params":{}}'
```

Add `-H 'Authorization: Bearer <token>'` when API authentication is on.

---

## In-process apps

An app that embeds the Engine calls the same methods through the C library (`cluaiz_cep`:
`cep_call` / `cep_free`, header `ffi/include/cep.h`), with the same JSON-RPC text as `/v1/cep`.
See [C library and FFI](../reference/c-pointer-fii.md).

---

## Config files (`~/.cluaiz/config/`)

| File | Purpose |
|------|---------|
| `settings.json` | Engine settings: load and speed, samplers, media limits, chat memory, context |
| `permission.json` | Port, host, API auth, security mode, default models |
| `hardware_profile.json` | The saved hardware probe |
| `model_registry.json` | Installed models |
| `tools_registry.json` | Installed skills, plugins and MCP servers |

Details: [engine configuration](../reference/engine-configuration.md).
