# Changelog

Every Cluaiz Engine release, newest first. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2027-01-01

377 commits. [Release page](https://github.com/cluaiz/cluaiz/releases/tag/v0.4.0) · [Release notes](https://github.com/cluaiz/cluaiz/blob/v0.4.0/.github/release-notes.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.3.0...v0.4.0)

Commits: [`f59fc91d`](https://github.com/cluaiz/cluaiz/commit/f59fc91d) (2026-12-16) to [`d1059f11`](https://github.com/cluaiz/cluaiz/commit/d1059f11) (2026-12-31)

### New
- **Voice calls:** `voice.*` runs a spoken conversation inside a chat, with turns, interruption and sentence-by-sentence speech; `work.*` hands longer tasks to background jobs.
- **Artifacts:** pages, documents and pictures made in a chat are kept as files, each for the person who made it, with versions, stars and pins (`artifacts.*`); `sessions.files` lists the files sent in each chat.
- **Websites and APIs:** `web.*` finds and reads the pages of a site, keeps the API keys of a project and calls its APIs without a plugin.
- **Commands with a terminal:** `system.exec` can start a command as a task with live output, and `system.terminal_input` sends it keys: an answer to a question, Enter, Ctrl+C.
- **Exact approval:** an HTTP or database write is approved for that one request, in chat, CEP and automations.
- **Automation steps:** read documents, make embeddings and speech, transcribe audio, start automations in other projects, and reach only the network hosts an automation names.
- **Model in its own process:** with `serving.isolate_models`, a crash of the chat model or the graphics driver leaves the server running.
- **Storage and deleting:** `storage.usage` shows what fills the disk; models, files, artifacts, chats, tools and automations go into the Recycle Bin or Trash, or permanently, as the setting `delete.mode` or the call says.
- **Instructions:** `CLUAIZ.md` holds what every chat should know, and `agent_files.json` says which project files a chat gets.
- **Automation model steps:** a model step can use a chat, attached files and tools.
- **For developers:** `sessions.list` filters by parent and kind, `tools.call` takes setting values for one call, plugins sign in with HTTP Basic and upload project files that were approved, and an extension sets the CORS headers of its own routes.

### Updated
- **API keys:** with login on, an API key can no longer change the sign-in settings; login can be switched alone without touching the keys, and `config.get` shows keys by name and hint only.
- **Many users:** a long prompt is read in pieces between the answers of the others, and a short request leaves the saved context of a chat in place.
- **Speech:** transcripts continue while the audio grows, and spoken words come with their times.
- **Cloud providers:** rate limits and full contexts are told apart, and the wait a provider names is followed.
- **Several people on one Engine:** notes, projects and automations answer only for those who may open them; a note, a chat message, an artifact version and an automation run name who made or started them.
- **Automations:** `automations.*` works on the project it names, and a project's tool automations are offered to its own chats.
- **Stop:** ends the wait for an approval, a tool or a provider at once, and on Windows every process a command started.

### Fixed
- **Stability:** an error inside llama.cpp while sampling, decoding, reading an image or sound, saving a state or unloading ends that request, and the server goes on.
- **Answers:** a decode that fails in the middle of an answer is reported as an error instead of a short answer.
- **Thinking models:** a tool call opened inside the thinking works, and the thinking budget stops counting where the thinking ends.
- **Speech beside chat:** a loaded chat model and a speech model no longer wait for each other.
- **Interrupted turns:** the tool work done before an error stays in the chat, and a retry goes on from it.
- **Remember:** "remember this" is kept as a note also when the message fits an installed tool.
- **Questions about a picture:** the answer no longer comes back empty when the model calls a tool for it.
- **Linux sandbox:** commands get their own temporary folder and do not see the sockets of the desktop session or of containers.
- **Storage:** queued messages and session headers stay complete when several writers work at once.
- **OpenAI clients:** a stream loop that reads `choices[0]` of every chunk works unchanged, and `/v1/audio/speech` takes `response_format: "wav"` and answers with the WAV file.
- **English speech:** words such as "one", "hundred", "truck" and "love" have their full vowel, and joined words ("forty-two", "p.m.", "lamp's", a typographic apostrophe) are said as words.
- **`cluaiz run`:** the markup of a tool call no longer appears in the answer.
- **Server and command together:** both may save into one home at the same moment, and no record is lost.
- **Damaged records:** a saved record that cannot be read no longer stops a list; it stays as it is, and `system.info` names it.

### Removed
- **Workflow files:** `.agents/workflows/` and its `/<name>` commands; a written procedure is a skill now (`.agents/skills/<name>/SKILL.md`). `workspace.index` has no `workflows` list any more.

### Upgrading from 0.3.0
- **Files of the Cluaiz home:** API keys, company sign-ins, MCP clients and automations open `workspace` and `models`, and read `tools` and `CLUAIZ.md`. Chats, users, settings and storage are reached with their own methods (`sessions.*`, `users.*`, `config.*`, `storage.*`). The owner's access is unchanged.
- **Owner only:** the sign-in settings, the approval mode, the sandbox, `ops.backup_dir`, the permissions of a tool and `tools.write_file`.
- **Automations and project records:** with an API key, change them with `automations.*` and `projects.*`, not as files.
- **Notes and projects:** `notes.*` and `projects.*` answer with what the user of the key may open. Those saved without a name belong to the owner of the Engine.
- **Folders of an automation:** one that was allowed the whole Cluaiz home needs the inner folders it works in named in its permissions.

### Upgrading from 0.2.0
- **API keys:** make a new key for each client with `cluaiz token create`, then restart the Engine. The App on the same computer connects as before.
- **Login:** stays as it was, on or off.
- **Carried over:** notes, prompts, context settings and installed models.
- **If you had API keys, set again:** the other settings of `permission.json`, such as the port and the listen address (`api_host`); your old values are in `permission.json.broken`. With a listen address of your own, start the first time with `CLUAIZ_HOST=<address>`.
- **Chats:** start new; the old chat files stay in the Cluaiz home.

## [0.3.0] - 2026-12-16

First beta, 240 commits. [Release page](https://github.com/cluaiz/cluaiz/releases/tag/v0.3.0) · [Release notes](https://github.com/cluaiz/cluaiz/blob/v0.3.0/.github/release-notes.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.2.0...v0.3.0)

Commits: [`8d9fc6bf`](https://github.com/cluaiz/cluaiz/commit/8d9fc6bf) (2026-12-01) to [`42e8a4de`](https://github.com/cluaiz/cluaiz/commit/42e8a4de) (2026-12-16)

### New
- **Database stores:** sessions, notes, agents, projects, prompts and automations can live in SQLite, Postgres, MySQL, MongoDB or a plugin store; files on disk stay the default.
- **Copy and switch stores:** `storage.copy` moves every record between stores, `storage.switch_primary` changes where new data goes, and replicas with an outbox keep writes safe while a database is down.
- **Users and organisations:** profiles, roles (owner, admin, member, viewer), sharing, per-organisation settings, OpenID Connect sign-in, and `system.backup` with `cluaiz restore`.
- **Projects and agents:** chats, agents, automations and facts grouped per project; agents with their own conversation inside a session, and the `agent_run` tool to hand a task to one.
- **Many users on one model:** `serving.slots` gives each request its own KV sequence and one shared decoding step; a full queue answers HTTP 429 with `Retry-After`.
- **API keys:** each key is its own user with a name, expiry, request windows and allowed method groups; `tokens.show`, `tokens.rotate`, access log and alerts.
- **Embeddings and activity:** vectors kept in the session log of every store and searched with `embeddings.*`; per-day activity and `usage.get`.

### Updated
- **Sessions:** chats are sessions on disk and in CEP (`memory.*` methods are now `sessions.*`), and session ids are made by the Engine.
- **Automations:** flows are automations that live in projects, runs are sessions, and `flows.*` is now `automations.*`.
- **CEP:** one verb per meaning (`models.delete`, `providers.delete`, `tools.uninstall`); method version 1 is frozen from this beta.
- **Settings:** lowercase values only, one name per setting, and a flat `gguf` section.
- **Long chats:** history appends instead of rewriting, so long sessions stay fast.
- **Cloud providers:** prompt caching marks for Claude and cached prompt tokens in usage.
- **Models:** Qwen4 models load, and Qwen3.5 tool calls parse.

### Removed
- `chat.import_app`, and the readers of the older storage layout (old chat folders, `kv_cache`, `registry.yaml`).

### Fixed
- **Model switching:** a switch waits for running turns and never unloads a model in use; a chat after `models.load` does not load the model again.
- **Tool calls:** `parallel_tool_calls` returns every call, and answer limits carry across tool steps and retries.
- **Storage:** note ids, activity and queued messages are kept once through copies, outages and a full disk; two Engines on one database keep every event once.
- **Security:** a wrong or revoked key is refused even with authentication off, and removing the last key keeps authentication on.
- **Timeouts:** a command timeout also ends the processes it started on Linux.
- **Pull:** only a gated Hugging Face repository asks for a license and token; a missing name says so, and a speech package in a layout the Engine does not run is refused before any download.
- **Stability:** the model registry is never read half-written, live VRAM readings no longer leak file handles, and user messages over 8 KB stay in history.

## [0.2.0] - 2026-11-30

First alpha, 310 commits. [Release page](https://github.com/cluaiz/cluaiz/releases/tag/v0.2.0) · [Release notes](https://github.com/cluaiz/cluaiz/blob/v0.2.0/.github/release-notes.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.1.0...v0.2.0)

Commits: [`aa514c94`](https://github.com/cluaiz/cluaiz/commit/aa514c94) (2026-11-16) to [`cd2a7d50`](https://github.com/cluaiz/cluaiz/commit/cd2a7d50) (2026-11-30)

### New
- **MoE from the SSD:** experts that do not fit in VRAM and RAM stream from the SSD, with prefetch of the next experts.
- **MTP:** the model guesses the next tokens and checks them in one step; on only where it is faster.
- **OS sandbox:** agent commands, MCP servers and plugins run confined on Linux, macOS and Windows.
- **MCP over HTTP:** connect to MCP servers on a URL; `cluaiz mcp add`.
- **Model loading:** live load steps, retry with less on the GPU, load history, unload one or all models.
- **RAM prompt cache:** a repeated prompt starts faster (off by default).
- **Chat:** `logit_bias` on local models, grammar with tools, reasoning effort follows speed, per-chat approval mode.

### Updated
- **Planner:** per-GPU plan in `cluaiz show`, partial MoE split, KV in RAM before CPU only.
- **PDFs:** only pages without text go to the vision model; Tesseract removed.
- **Small models:** get only the tools they need.

### Fixed
- **Tool calls:** no repeat loops, one final answer at the step limit, `response_format` and `tool_choice` work with tools, one token budget per reply.
- **Images:** GPU vision requests no longer fail after the first.
- **Busy server:** requests wait in line instead of failing.
- **GPU:** free VRAM for every NVIDIA GPU, ONNX speech falls back to the CPU, `calibrate` crash fixed.
- **Security:** git hooks read-only in the sandbox, session token never reachable from the workspace.

## [0.1.0] - 2026-11-16

First developer preview, 1137 commits. [Release page](https://github.com/cluaiz/cluaiz/releases/tag/v0.1.0) · [Release notes](https://github.com/cluaiz/cluaiz/blob/v0.1.0/.github/release-notes.md) · [All commits](https://github.com/cluaiz/cluaiz/commits/v0.1.0)

Commits: [`03c2e9d4`](https://github.com/cluaiz/cluaiz/commit/03c2e9d4) (2026-04-26) to [`8bb781c9`](https://github.com/cluaiz/cluaiz/commit/8bb781c9) (2026-11-16)

### Included

**Models and inference**
- GGUF and ONNX models in one Engine: chat with tool calls and thinking; images, audio, video frames and documents in chat; text to speech (Kokoro and others); speech to text (Whisper, Moonshine); text and image embeddings.
- Model providers: any OpenAI-compatible API used as `<provider>/<model>` beside installed models, with the Engine's memory and tools.
- Documents: `/v1/ingest` and `cluaiz ingest` turn text, code, PDF and DOCX into text, chunks or vectors, with or without a model.
- Model store: download from the registry or Hugging Face, inspect, remove; default chat and vector model.

**Placement and speed**
- Planner picks full GPU, GPU + RAM split, MoE experts in RAM or CPU only on every load, with context size and KV cache type; remembers what each load really took; refuses a model that fits nowhere; `cluaiz show` explains the plan.
- Prompt cache reuse across turns, KV cache control, prompt chunks shaped for split models, best CPU build picked at start.

**Memory and context**
- Chat memory: earlier messages that no longer fit are recalled when needed; search, export, import and grants.
- Notes, workspace memory (remember, forget, index), saved prompts, and context reports of what went into each prompt.

**Agent, tools and flows**
- `cluaiz agent`: coding agent that reads, searches and edits files and runs commands in a folder, asking before each change.
- Tools: skills, plugins and MCP servers installed from the cluaiz-tools registry, with per-tool permissions, settings and approvals.
- Flows: automation files of steps (tool, call, agent, ask, approve, if, switch, each, parallel, repeat, wait, code and more) with triggers, webhooks, run history, validation and `cluaiz flow`.

**APIs**
- OpenAI-compatible chat, embeddings, speech, transcription and models routes; `/api/chat`, `/api/tags`, `/api/pull`.
- CEP: one JSON-RPC 2.0 protocol with methods for system, config, tasks, tokens, models, providers, chat, memory, notes, prompts, context, KV, audio, files, workspace, tools, approvals and flows, over HTTP, MCP (`/mcp`, `cluaiz mcp-server`) or a C library.

**Security**
- Sandboxed or full access per Engine and per tool, approvals outside the workspace, blocked destructive commands and credential paths, API tokens, audit log.

**CLI**
- `run`, `agent`, `pull`, `list`, `rm`, `show`, `serve`, `ps`, `bench`, `status`, `calibrate`, `config`, `permission`, `token`, `model`, `provider`, `skill`, `plugin`, `mcp`, `mcp-server`, `flow`, `ingest`, `self update`, `self uninstall`.

**Platforms**
- Windows, Linux x64 and ARM64, macOS on Apple Silicon; CUDA 12 and 13, Vulkan and Metal packs; one-line installer that checks every file.
