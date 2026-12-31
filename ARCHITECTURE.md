# Cluaiz Engine Architecture

This page describes how the Engine is built today. It lists only what is in the code. Planned
work is marked as planned.

## 1. Ways in

| Entry | What it is | Code |
|---|---|---|
| `cluaiz` CLI | All commands: `run` (chat), `agent` (terminal coding agent), `pull`, `serve`, `config`, … | `cmd/` |
| HTTP server | `cluaiz serve`: OpenAI- and Ollama-style chat, embeddings, audio and models, `/v1/ingest`, `/v1/cep`, `/mcp`, `/health`, `/metrics` | `api/src/routes.rs` |
| Local pipe or socket | `cluaiz serve --native-endpoint <pipe>`: no TCP port, session token required | `api/src/native/` |
| C library | `cluaiz_cep.dll` / `libcluaiz_cep.so` with `cep_call(json)` and `cep_free` | `ffi/` |
| MCP | `/mcp` over HTTP and `cluaiz mcp-server` over stdio; read-only CEP methods only | `api/src/cep/mcp.rs` |

New features are added as CEP methods (JSON-RPC 2.0, names are `group.verb`), not as new REST
routes. See [docs/api/cep/README.md](docs/api/cep/README.md).

## 2. Crates

| Crate | Folder | Job |
|---|---|---|
| `cmd` | `cmd/` | The `cluaiz` program: CLI commands, terminal agent, interactive chat |
| `cluaiz-api` | `api/` | HTTP server, chat pipeline (preflight, tool loop, recall), CEP methods |
| `cluaiz-cep` | `cep/` | JSON-RPC envelope, method registry, scopes, approvals, tasks, OpenRPC |
| `cluaiz-agents` | `agents/` | Installed tools (skills, plugins, MCP), tool search, chat memory store, notes, `.agents/` workspace files |
| `cluaiz-context` | `context/` | Context planner, Chat Map (cards, BM25 recall), compaction, context policy |
| `cluaiz-security` | `security/` | `permission.json` schema, API tokens, audit log |
| `cluaiz-terminal` | `terminal/` | TUI library used by the terminal agent |
| `cluaiz-ffi` | `ffi/` | The C library |
| `cluaiz-core` | `engine/core/` | Settings, paths, managed prompts, chat and media types |
| `cluaiz-runtime` | `engine/runtime/` | `EngineHost`: model load and unload, KV cache save and restore, media admission, memory sharing between models |
| `cluaiz-plan` | `engine/plan/` | Planner: how a model is split across GPU, RAM and disk on this machine |
| `cluaiz-hardware` | `engine/hardware/` | CPU, RAM and GPU probe |
| `cluaiz-models` | `engine/models/` | Model registry, downloads, GGUF and ONNX probing |
| `llama-engine` | `engine/llama/` | Rust bindings to llama.cpp (GGUF): chat, multimodal, speech, embeddings |
| `onnx-engine` | `engine/onnx/` | ONNX Runtime: TTS, STT, text and image embeddings, CUDA/cuDNN setup |
| `cluaiz-media` | `engine/media/` | Image, audio, video and document decoding |
| `cluaiz-automation` | `automation/core/` | Automation, outside the Engine: the automation format, checks, expressions, runner and run records |
| `cluaiz-automation-host` | `automation/host/` | Runs Automation next to the server: the `automations.*` methods, and steps that reach the Engine only through CEP methods and the chat pipeline |

## 3. How a chat request runs

1. **Route.** `POST /v1/chat/completions` reaches `api/src/handlers/chat/` (Ollama's `/api/chat` too, through `handlers/ollama.rs`).
2. **Preflight** (`preflight/`) builds the prompt in zones:
   - the system prompt and managed prompts (`engine/core/prompts/*.md`);
   - the project's agent files (`AGENTS.md`, `.agents/rules`, memory), when `project_files` is on;
   - chat history from the event log, the Chat Map recall and the confirmed notes;
   - the cards of the installed tools that fit the message (`agents/src/tool_search.rs`).
3. **Placement.** `EngineHost` loads the model with the plan from `engine/plan` (GPU layers, KV
   cache size, offload), or reuses the loaded one.
4. **Generation.** llama.cpp generates. Tool calls go through the agent turn core
   (`agents/src/turn.rs`), the same one the terminal agent uses; the API's part is
   `api_turn.rs` (tools, approvals, SSE chunks) and `tool_turns.rs`. Calls that need approval wait
   for the owner.
5. **Save.** The turn is written to the event log; the KV cache is saved so the next turn reuses
   the shared prefix.

When the context fills up, compaction removes the tool hints of older turns and turns old tool results into short placeholders; the
messages stay in the event log and recall still finds them.

## 4. Memory

Memory needs no vector database and no graph database. It is:

- an append-only event log per chat;
- the Chat Map: cards per turn, searched with BM25 word matching;
- notes: facts the model proposes and the user confirms; project facts move to
  `.agents/memory/<name>.md` in the project folder;
- the saved KV cache of each chat.

With an embedding model installed, notes and project facts are matched by meaning
(`api/src/handlers/chat/semantic.rs`), and `embeddings.search` searches chats, notes, facts and documents.
Each vector is an event in the log of its session. Without a model, words are matched. More:
[docs/engine/embeddings.md](docs/engine/embeddings.md).

## 5. Models and hardware

- GGUF models run through llama.cpp, linked into the program. GPU support comes from the DLLs or
  shared libraries next to the executable (CPU core build plus CUDA 12, CUDA 13 or Vulkan packs).
- ONNX models run through ONNX Runtime (TTS, STT, embeddings).
- The planner reads the hardware profile and the model's size and decides how many layers go on
  the GPU, the KV cache size, and when idle models are unloaded to make room.

With `serving.slots` above 1, several chats are answered at once on the loaded model. With
`serving.isolate_models`, the chat model runs in a process of its own (`engine/runtime/src/runner/`), so a
crash of it does not end the server.

## 6. OS sandbox

Agent commands, MCP servers and native plugins run confined on Linux (bubblewrap) and macOS (sandbox-exec) with
the default `os_sandbox: auto`. On Windows an AppContainer is used with `os_sandbox: required`
(`agents/src/execution/os_sandbox.rs`).

## More

- Engine crates: [engine/README.md](engine/README.md)
- Chat API: [docs/api/inference/chat_completions.md](docs/api/inference/chat_completions.md)
- Terminal agent: [docs/cmd/agent.md](docs/cmd/agent.md)
- Install layout: [docs/deployments/install-layout.md](docs/deployments/install-layout.md)
