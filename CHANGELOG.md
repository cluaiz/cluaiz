# Changelog

Every Cluaiz Engine release, newest first. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-11-30

First alpha, 310 commits. [Release page](https://github.com/cluaiz/cluaiz/releases/tag/v0.2.0) · [Release notes](https://github.com/cluaiz/cluaiz/blob/v0.2.0/.github/release-notes.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.1.0...v0.2.0)

Commits: [`aa514c94`](https://github.com/cluaiz/cluaiz/commit/aa514c94) (2026-11-16) to [`cd2a7d50`](https://github.com/cluaiz/cluaiz/commit/cd2a7d50) (2026-11-30)

### New
- **MoE from the SSD:** experts that do not fit in VRAM and RAM stream from the SSD, with prefetch of the next experts.
- **MTP (experimental):** the model guesses the next tokens and checks them in one step; on only where it is faster.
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
