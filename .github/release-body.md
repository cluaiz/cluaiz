## Cluaiz Engine 0.3.0 (beta)

**[Full release notes, every commit](https://github.com/cluaiz/cluaiz/blob/v0.3.0/.github/release-notes.md)** · [Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.2.0...v0.3.0)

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

Found a bug? Open an issue with the output of `cluaiz --version` and `cluaiz status`.

## Install

**Linux and macOS**

```sh
curl -fsSL https://cluaiz.com/install.sh | bash
```

**Windows** (Command Prompt or PowerShell)

```powershell
powershell -c "irm https://cluaiz.com/install.ps1 | iex"
```

The installer picks the files for your machine and checks them against `SHA256SUMS.txt`.

## Files

| File | Who needs it |
|---|---|
| `cluaiz-<version>-<os>.zip` / `.tar.gz` | Everyone. The CLI, API and engine; runs every model on the CPU and picks the best CPU code for your processor. |
| `…-llama-cuda13` + `…-cudart13` + `…-onnx-cuda13` | NVIDIA RTX 30 / 40 / 50 with a CUDA 13 driver (580+); RTX 20 and other Turing GPUs with a driver for CUDA 13.4 or newer. |
| `…-llama-cuda12` + `…-cudart12` + `…-onnx-cuda12` | Other NVIDIA GPUs (GTX 900 / 10 series, Turing on an older driver). |
| `…-llama-vulkan` | AMD, Intel Arc and other GPUs with a Vulkan driver (GGUF models). |

`llama-*` files are the GPU drivers for GGUF models, `onnx-*` for ONNX models (speech, transcription). The NVIDIA cuDNN library that `onnx-cuda*` needs is downloaded by the engine from NVIDIA on first use.

To install by hand, unpack the core and the GPU files into the same folder. A GPU driver whose GPU or NVIDIA / AMD driver is missing is skipped, and models run on the CPU.
