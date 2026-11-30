## Cluaiz Engine 0.2.0 (alpha)

The first alpha after the 0.1.0 developer preview: **310 commits** from [`aa514c94`](https://github.com/cluaiz/cluaiz/commit/aa514c94) (2026-11-16) to [`cd2a7d50`](https://github.com/cluaiz/cluaiz/commit/cd2a7d50) (2026-11-30). Every commit is listed below; click a hash to open it on GitHub.

[Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [Compare v0.1.0...v0.2.0](https://github.com/cluaiz/cluaiz/compare/v0.1.0...v0.2.0)

### At a glance

| Kind | Commits |
|---|---:|
| New features | 53 |
| Fixes | 78 |
| Build, CI, refactors and cleanup | 18 |
| Docs | 82 |
| Tests and test runs | 79 |
| **Total** | **310** |

### Areas

| Area | New | Fixed | Updated |
|---|---:|---:|---:|
| [MoE models and SSD streaming](#moe-models-and-ssd-streaming) | 5 | 2 | 0 |
| [MTP speculative decoding](#mtp-speculative-decoding) | 5 | 2 | 0 |
| [Model loading and planner](#model-loading-and-planner) | 5 | 9 | 1 |
| [Hardware detection](#hardware-detection) | 0 | 5 | 1 |
| [OS sandbox and security](#os-sandbox-and-security) | 8 | 11 | 0 |
| [MCP](#mcp) | 10 | 0 | 0 |
| [Chat, tool calls and structured output](#chat-tool-calls-and-structured-output) | 6 | 21 | 1 |
| [Agents and automation](#agents-and-automation) | 2 | 2 | 0 |
| [API and CEP](#api-and-cep) | 6 | 6 | 0 |
| [Speech, vision, documents and cloud providers](#speech-vision-documents-and-cloud-providers) | 2 | 8 | 1 |
| [CLI, logs and installer](#cli-logs-and-installer) | 3 | 6 | 0 |
| [Docs tooling](#docs-tooling) | 1 | 2 | 0 |
| [Build, CI and cleanup](#build-ci-and-cleanup) | 0 | 4 | 14 |
| [Docs](#docs) | | | 82 |
| [Tests and test runs](#tests-and-test-runs) | | | 79 |

### MoE models and SSD streaming

**New**

- MoE expert prefetch setting, off by default (fork a2d0fbed9) · [`f25d2f6f`](https://github.com/cluaiz/cluaiz/commit/f25d2f6f) · 2026-11-22
- Expert prefetch Auto on only for a MoE cache of at least 20% of the experts on Linux · [`2419189e`](https://github.com/cluaiz/cluaiz/commit/2419189e) · 2026-11-23
- CLUAIZ_MOE_CACHE=on test switch forces the MoE cache on a split read from disk; default plans unchanged · [`47d5d9aa`](https://github.com/cluaiz/cluaiz/commit/47d5d9aa) · 2026-11-22
- Opt-in skip of the load-time prefetch of experts for models larger than free RAM · [`fc8242b8`](https://github.com/cluaiz/cluaiz/commit/fc8242b8) · 2026-11-24
- Card-sized VRAM gap, partial MoE split and KV in RAM before CPU only · [`f9ce0d7e`](https://github.com/cluaiz/cluaiz/commit/f9ce0d7e) · 2026-11-17

**Fixed**

- A MoE model read from disk takes KV Q8 when that keeps more experts off the disk · [`7d8e5f85`](https://github.com/cluaiz/cluaiz/commit/7d8e5f85) · 2026-11-18
- Windows expert prefetch asks each slice once; Auto stays off · [`558e8e09`](https://github.com/cluaiz/cluaiz/commit/558e8e09) · 2026-11-24

### MTP speculative decoding

**New**

- MTP speculative decoding over llama.cpp's draft-mtp drafter (experimental, CLUAIZ_MTP=on) · [`abd5526f`](https://github.com/cluaiz/cluaiz/commit/abd5526f) · 2026-11-19
- MTP setting, real-text bench and correct MTP timings · [`779f21a6`](https://github.com/cluaiz/cluaiz/commit/779f21a6) · 2026-11-19
- MTP Auto by default: load rules (disk, memory headroom, stored measurement) and a per-answer guard that stops guessing where it is slower; bench compares off, on and auto · [`ed436fbe`](https://github.com/cluaiz/cluaiz/commit/ed436fbe) · 2026-11-20
- Bench --mtp-compare alternates MTP off and on, measures every placement, VRAM taken and temperature; MTP prompt time by wall clock · [`28decca3`](https://github.com/cluaiz/cluaiz/commit/28decca3) · 2026-11-20
- MTP draft counts in chat usage (usage.mtp) and the kept share in verbose cluaiz run; record run 25 · [`22154a6d`](https://github.com/cluaiz/cluaiz/commit/22154a6d) · 2026-11-20

**Fixed**

- CLUAIZ_MTP=off/0/false/no turns MTP off · [`295e5c95`](https://github.com/cluaiz/cluaiz/commit/295e5c95) · 2026-11-24
- The plan's MTP log line names the CLUAIZ_MTP override when it is set · [`cfa597f2`](https://github.com/cluaiz/cluaiz/commit/cfa597f2) · 2026-11-25

### Model loading and planner

**New**

- Live chat-model load steps; models.load is a task with progress · [`7aac1eea`](https://github.com/cluaiz/cluaiz/commit/7aac1eea) · 2026-11-19
- A failed load is retried in smaller placements, at most three loads; READMEs cover the load history and live steps · [`18540244`](https://github.com/cluaiz/cluaiz/commit/18540244) · 2026-11-19
- Load history of every chat-model load, refusal, failure and unload, read with models.load_history · [`2dfade20`](https://github.com/cluaiz/cluaiz/commit/2dfade20) · 2026-11-19
- Plan report per device in cluaiz show, HF file sizes, rejected plans with numbers · [`9ef947cc`](https://github.com/cluaiz/cluaiz/commit/9ef947cc) · 2026-11-18
- Full show layout and load summary from one report, tested step-down, user GGML_LOG_LEVEL · [`72a55c67`](https://github.com/cluaiz/cluaiz/commit/72a55c67) · 2026-11-18

**Fixed**

- A failed load says llama.cpp's reason for each placement, and only a lack of memory is retried · [`599acd9d`](https://github.com/cluaiz/cluaiz/commit/599acd9d) · 2026-11-19
- Never plan more VRAM than the GPU has free after a spilled load · [`a6655c3f`](https://github.com/cluaiz/cluaiz/commit/a6655c3f) · 2026-11-17
- Sliding-window KV at window size, tight VRAM gap, step down after a full GPU · [`d5f964ab`](https://github.com/cluaiz/cluaiz/commit/d5f964ab) · 2026-11-18
- Sliding-window KV follows llama.cpp's default pattern, and learned margins of the old estimate are dropped · [`a7d00f1f`](https://github.com/cluaiz/cluaiz/commit/a7d00f1f) · 2026-11-18
- The plan explanation after a load retry names n_cpu_moe as the log line and the load event do · [`82486361`](https://github.com/cluaiz/cluaiz/commit/82486361) · 2026-11-21
- Hand off the Tokio worker during a llama.cpp load so load events reach CEP while it runs · [`ede0c495`](https://github.com/cluaiz/cluaiz/commit/ede0c495) · 2026-11-30
- Pull leaves out GGUF quantizations the bundled llama.cpp cannot read · [`84c93621`](https://github.com/cluaiz/cluaiz/commit/84c93621) · 2026-11-19
- The registry lookup waits for a slow connection and says when the internet is the problem · [`ea507442`](https://github.com/cluaiz/cluaiz/commit/ea507442) · 2026-11-19
- Name the GGUF quantization and count parameters in models.list instead of file type 15 and Unknown · [`5d4f1bd4`](https://github.com/cluaiz/cluaiz/commit/5d4f1bd4) · 2026-11-30

**Updated**

- Move the planner tests to planner/tests.rs · [`effe78f0`](https://github.com/cluaiz/cluaiz/commit/effe78f0) · 2026-11-18

### Hardware detection

**Fixed**

- Every NVIDIA GPU gets a live free-VRAM reading, not only GPU 0 · [`0189687d`](https://github.com/cluaiz/cluaiz/commit/0189687d) · 2026-11-22
- Drive type is read per disk (SSD, HDD, Unknown) instead of copying the first disk's type to every drive · [`aa4ac357`](https://github.com/cluaiz/cluaiz/commit/aa4ac357) · 2026-11-22
- Drop the disk speed test that wrote to the drive root (0 without admin rights); no code read its numbers · [`5d7e8f37`](https://github.com/cluaiz/cluaiz/commit/5d7e8f37) · 2026-11-22
- Memory speed on Windows comes from Win32_PhysicalMemory, not the missing wmic · [`44c467be`](https://github.com/cluaiz/cluaiz/commit/44c467be) · 2026-11-22
- A poisoned profile cache lock is recovered instead of panicking; estimated fields are marked as estimates · [`bca7ea59`](https://github.com/cluaiz/cluaiz/commit/bca7ea59) · 2026-11-21

**Updated**

- Remove telemetry.rs, a polling thread no code called · [`6d921b72`](https://github.com/cluaiz/cluaiz/commit/6d921b72) · 2026-11-21

### OS sandbox and security

**New**

- OS sandbox module: bubblewrap confinement of agent commands on Linux, auto/required/off modes (not wired yet) · [`518e3ad0`](https://github.com/cluaiz/cluaiz/commit/518e3ad0) · 2026-11-20
- Confine agent shell, direct and PTY commands with the OS sandbox (CLUAIZ_OS_SANDBOX auto|required|off; home secrets masked even when the workspace is home) · [`4fde0886`](https://github.com/cluaiz/cluaiz/commit/4fde0886) · 2026-11-20
- Confine MCP servers and native plugins with the OS sandbox; tool network follows its permission; agent and tool policies share one builder · [`efb9bd7c`](https://github.com/cluaiz/cluaiz/commit/efb9bd7c) · 2026-11-20
- MacOS OS sandbox backend (sandbox-exec profile with the same rules as bubblewrap) · [`0d5bf64d`](https://github.com/cluaiz/cluaiz/commit/0d5bf64d) · 2026-11-20
- Windows OS sandbox with AppContainer through a helper run of the binary; required mode confines, auto stays unconfined on Windows (run 27) · [`ff47ec41`](https://github.com/cluaiz/cluaiz/commit/ff47ec41) · 2026-11-20
- Os_sandbox setting in permission.json (auto|required|off) with cluaiz permission os-sandbox and CEP config.set; the env var wins for one run · [`09f34d80`](https://github.com/cluaiz/cluaiz/commit/09f34d80) · 2026-11-21
- /permissions and /strict say whether commands are OS-confined here; execution README documents the OS sandbox · [`73ae9f5e`](https://github.com/cluaiz/cluaiz/commit/73ae9f5e) · 2026-11-20
- Confined commands see the toolchains under home read-only; mask only secret paths that exist; real-machine OS sandbox check (run 28) · [`fae2bf7b`](https://github.com/cluaiz/cluaiz/commit/fae2bf7b) · 2026-11-21

**Fixed**

- Use bubblewrap only when a probe run can create its namespaces (WSL1, containers, hardened kernels fall back as no backend) · [`0ec07253`](https://github.com/cluaiz/cluaiz/commit/0ec07253) · 2026-11-20
- The OS sandbox binds only toolchain roots that exist; a missing PATH folder failed every bubblewrap command on the GitHub Ubuntu runner · [`21138f62`](https://github.com/cluaiz/cluaiz/commit/21138f62) · 2026-11-22
- A workspace at or above the Cluaiz home is never confined (auto warns, required refuses); its bind reopened the token and config · [`de54eee5`](https://github.com/cluaiz/cluaiz/commit/de54eee5) · 2026-11-22
- The open folder before a project is the empty <Cluaiz home>/workspace, not the home with the session token; memory saved there goes to its .agents/memory · [`1dda50a8`](https://github.com/cluaiz/cluaiz/commit/1dda50a8) · 2026-11-22
- Git hooks and config in the workspace stay read-only and .git cannot be swapped, on bubblewrap, Seatbelt and AppContainer; a confined command planted code that git ran later unconfined · [`1a99cd8c`](https://github.com/cluaiz/cluaiz/commit/1a99cd8c) · 2026-11-22
- On Windows a secret folder inside the workspace is really hidden; the container's deny ACE did not stop reads or writes · [`92138d47`](https://github.com/cluaiz/cluaiz/commit/92138d47) · 2026-11-22
- Seatbelt rules also name the resolved path, so git hooks stay read-only in a workspace under /var or /tmp; git in the macOS sandbox reads no global config instead of stopping on ~/.gitconfig · [`25b5ff91`](https://github.com/cluaiz/cluaiz/commit/25b5ff91) · 2026-11-22
- A WebAssembly plugin that declares nothing runs without approval in sandboxed mode; every math call asked though it can reach nothing · [`8ee81f9d`](https://github.com/cluaiz/cluaiz/commit/8ee81f9d) · 2026-11-22
- Workspace.set refuses the Cluaiz home, so the files tool never lists its session token · [`4b5320fd`](https://github.com/cluaiz/cluaiz/commit/4b5320fd) · 2026-11-23
- The Cluaiz home's default workspace never reads an enclosing repository's agent files · [`b15ab8dc`](https://github.com/cluaiz/cluaiz/commit/b15ab8dc) · 2026-11-24
- A broken permission.json is logged and kept as .broken; saves are written whole (temp file and rename) · [`df580093`](https://github.com/cluaiz/cluaiz/commit/df580093) · 2026-11-21

### MCP

**New**

- Streamable HTTP transport for MCP servers · [`2305c932`](https://github.com/cluaiz/cluaiz/commit/2305c932) · 2026-11-26
- Add an HTTP MCP server from the CLI · [`15d6a704`](https://github.com/cluaiz/cluaiz/commit/15d6a704) · 2026-11-27
- Support MCP 2026-07-28 servers in the HTTP client · [`0c8da6f3`](https://github.com/cluaiz/cluaiz/commit/0c8da6f3) · 2026-11-27
- Server/discover and stateless 2026-07-28 requests on /mcp · [`b694483a`](https://github.com/cluaiz/cluaiz/commit/b694483a) · 2026-11-27
- X-mcp-header mirroring in the HTTP client (2025-11-25 not offered yet: needs SSE resume) · [`2809cb4f`](https://github.com/cluaiz/cluaiz/commit/2809cb4f) · 2026-11-27
- On HeaderMismatch (-32020) from a 2026-07-28 server, re-list tools and retry the call once · [`8154268a`](https://github.com/cluaiz/cluaiz/commit/8154268a) · 2026-11-27
- Refuse an integer outside +-(2^53-1) in an Mcp-Param header instead of sending it · [`fa31802f`](https://github.com/cluaiz/cluaiz/commit/fa31802f) · 2026-11-27
- Resume a closed POST reply stream with GET and Last-Event-ID, waiting the retry time (SEP-1699) · [`cd1ceb9a`](https://github.com/cluaiz/cluaiz/commit/cd1ceb9a) · 2026-11-27
- Offer protocol version 2025-11-25 in the legacy initialize · [`a801daad`](https://github.com/cluaiz/cluaiz/commit/a801daad) · 2026-11-27
- Re-read an HTTP server's tool list after its ttlMs (default 300 s) · [`2f1282a5`](https://github.com/cluaiz/cluaiz/commit/2f1282a5) · 2026-11-27

### Chat, tool calls and structured output

**New**

- Auto reasoning effort follows the measured decode speed · [`df5773e9`](https://github.com/cluaiz/cluaiz/commit/df5773e9) · 2026-11-21
- Close a spent thinking budget at a line end with a wrap-up sentence · [`6d85aa65`](https://github.com/cluaiz/cluaiz/commit/6d85aa65) · 2026-11-21
- RAM prompt cache like llama-server --cache-ram, off by default (CLUAIZ_PROMPT_CACHE_MB); a repeated prompt restores its saved state instead of recomputing · [`f6992efe`](https://github.com/cluaiz/cluaiz/commit/f6992efe) · 2026-11-22
- Logit_bias for local GGUF models through llama.cpp's logit-bias sampler · [`da22cab3`](https://github.com/cluaiz/cluaiz/commit/da22cab3) · 2026-11-23
- Opt-in grammar for response_format with tools: a tool call or the schema's JSON · [`62aa7c52`](https://github.com/cluaiz/cluaiz/commit/62aa7c52) · 2026-11-26
- Small models get only client tools, bound tools and tool search · [`6b054f19`](https://github.com/cluaiz/cluaiz/commit/6b054f19) · 2026-11-26

**Fixed**

- Stop repeated identical tool calls: reuse on the second, end steps on the third · [`5fd0977d`](https://github.com/cluaiz/cluaiz/commit/5fd0977d) · 2026-11-26
- One final answer without tools when the tool loop hits the step or repeat limit · [`eb920d61`](https://github.com/cluaiz/cluaiz/commit/eb920d61) · 2026-11-24
- A tool call left at the step limit is no longer returned as reasoning_content · [`f6970034`](https://github.com/cluaiz/cluaiz/commit/f6970034) · 2026-11-24
- A native tool call cut by the token limit is not sent on, so it is not run · [`b62e4e3b`](https://github.com/cluaiz/cluaiz/commit/b62e4e3b) · 2026-11-25
- Max_completion_tokens wins and the limit is one budget for the whole tool loop · [`95476879`](https://github.com/cluaiz/cluaiz/commit/95476879) · 2026-11-25
- Stop strings and max_completion_tokens work on installed models; stop may be a string (run 34) · [`66cefffe`](https://github.com/cluaiz/cluaiz/commit/66cefffe) · 2026-11-21
- Response_format, grammar and tool_choice work together with tools · [`9dde6a3e`](https://github.com/cluaiz/cluaiz/commit/9dde6a3e) · 2026-11-24
- Response_format with callable tools no longer blocks tool calls · [`e72069a0`](https://github.com/cluaiz/cluaiz/commit/e72069a0) · 2026-11-25
- Response_format without tools keeps thinking, as llama-server · [`e654894f`](https://github.com/cluaiz/cluaiz/commit/e654894f) · 2026-11-24
- A JSON schema llama.cpp cannot use keeps the answer parser · [`909a2d2f`](https://github.com/cluaiz/cluaiz/commit/909a2d2f) · 2026-11-25
- Tool_choice none returns a call the model writes anyway as answer text · [`bbdd9706`](https://github.com/cluaiz/cluaiz/commit/bbdd9706) · 2026-11-25
- Image and audio tool steps drop tool_choice after the first answer · [`afb5b8e3`](https://github.com/cluaiz/cluaiz/commit/afb5b8e3) · 2026-11-25
- The final answer at the step limit offers no tools on image and audio requests · [`99a3000a`](https://github.com/cluaiz/cluaiz/commit/99a3000a) · 2026-11-25
- Image and audio requests get the same tool schemas as text requests · [`1ffb2f82`](https://github.com/cluaiz/cluaiz/commit/1ffb2f82) · 2026-11-24
- Give image and audio tool steps the functions of tools loaded with load_tool · [`46b2ff1e`](https://github.com/cluaiz/cluaiz/commit/46b2ff1e) · 2026-11-26
- Put a user message's media before its text on image requests · [`0961d0ee`](https://github.com/cluaiz/cluaiz/commit/0961d0ee) · 2026-11-25
- Reuse the KV cache across turns of a conversation sent without a session id · [`9e8d01df`](https://github.com/cluaiz/cluaiz/commit/9e8d01df) · 2026-11-18
- A saved flow offered in a chat stays offered, so the tool list and the KV cache stay · [`84bb628b`](https://github.com/cluaiz/cluaiz/commit/84bb628b) · 2026-11-18
- Send the streamed usage chunk when stream_options.include_usage is true · [`81ebe35f`](https://github.com/cluaiz/cluaiz/commit/81ebe35f) · 2026-11-17
- Installed models refuse n > 1, logprobs, top_logprobs and logit_bias with a 400 that names the field instead of ignoring them · [`2507171c`](https://github.com/cluaiz/cluaiz/commit/2507171c) · 2026-11-22
- Chat and ingest attachment requests wait in line for the running one (up to 120 s) instead of media_busy at once; queue contract tests · [`75fe09d3`](https://github.com/cluaiz/cluaiz/commit/75fe09d3) · 2026-11-21

**Updated**

- One end-of-turn path for streaming and non-streaming; always send usage with real token counts · [`a9be8513`](https://github.com/cluaiz/cluaiz/commit/a9be8513) · 2026-11-18

### Agents and automation

**New**

- Per-chat approval mode · [`8906e9d4`](https://github.com/cluaiz/cluaiz/commit/8906e9d4) · 2026-11-23
- The terminal agent gives one final answer without tools at the step or repeat limit · [`d7748fd1`](https://github.com/cluaiz/cluaiz/commit/d7748fd1) · 2026-11-25

**Fixed**

- Flows.run_get gives a running step its id and kind; the App rejected the reply and stopped watching the run · [`e22745c9`](https://github.com/cluaiz/cluaiz/commit/e22745c9) · 2026-11-22
- Read the flow catalog snapshot only when a flow has a tool trigger; chat preflight tools part 15-17 ms to 1-2 ms without one · [`ef6a7113`](https://github.com/cluaiz/cluaiz/commit/ef6a7113) · 2026-11-21

### API and CEP

**New**

- Models.unload frees one loaded model or all of them · [`2c0021ee`](https://github.com/cluaiz/cluaiz/commit/2c0021ee) · 2026-11-26
- System.events reads Engine events by cursor with a long poll · [`88e40500`](https://github.com/cluaiz/cluaiz/commit/88e40500) · 2026-11-22
- Ollama's /api/chat, /api/generate, /api/embed and /api/version in Ollama's shape; the Ollama Python library works (run 36) · [`db4e286b`](https://github.com/cluaiz/cluaiz/commit/db4e286b) · 2026-11-21
- Ollama's /api/show answers an installed model's details and GGUF header in Ollama's shape, 404 for an unknown model · [`f45cb715`](https://github.com/cluaiz/cluaiz/commit/f45cb715) · 2026-11-22
- Ollama's /api/ps lists the loaded chat model with its planned VRAM and context (run 37) · [`10e9a8fb`](https://github.com/cluaiz/cluaiz/commit/10e9a8fb) · 2026-11-21
- Ollama DELETE /api/delete · [`a5277c0b`](https://github.com/cluaiz/cluaiz/commit/a5277c0b) · 2026-11-26

**Fixed**

- Embedding and speech requests wait in line for the running one (up to 120 s) instead of HTTP 429 at once (run 26) · [`fe21984c`](https://github.com/cluaiz/cluaiz/commit/fe21984c) · 2026-11-20
- Config.get reports the port the server listens on, not only the saved one · [`75826a83`](https://github.com/cluaiz/cluaiz/commit/75826a83) · 2026-11-23
- Keep_alive takes Ollama durations ("5m", "30s", "1h"); /api/tags sends the model file's time (run 35) · [`426c7150`](https://github.com/cluaiz/cluaiz/commit/426c7150) · 2026-11-21
- /api/tags and /api/ps count a GGUF model's parameters from its header when the registry says Unknown · [`a25d6c63`](https://github.com/cluaiz/cluaiz/commit/a25d6c63) · 2026-11-22
- /api/chat sends only the client's messages and tools, no Engine additions · [`b8a1efdf`](https://github.com/cluaiz/cluaiz/commit/b8a1efdf) · 2026-11-24
- Ollama /api/generate sends only the prompt, with no tools, agent files or notes · [`bfeedaab`](https://github.com/cluaiz/cluaiz/commit/bfeedaab) · 2026-11-24

### Speech, vision, documents and cloud providers

**New**

- Download PDFium on first use, send only pages without text to the vision model, remove Tesseract · [`447d76bd`](https://github.com/cluaiz/cluaiz/commit/447d76bd) · 2026-11-27
- Cloud model records keep kind and catalogue metadata, Gemini TTS, cloud media defaults · [`7f67b284`](https://github.com/cluaiz/cluaiz/commit/7f67b284) · 2026-11-23

**Fixed**

- Image requests on a GPU projector no longer fail after the first, and text parts keep their line break · [`e936c574`](https://github.com/cluaiz/cluaiz/commit/e936c574) · 2026-11-23
- Retry speech on CPU for more CUDA error texts (cublasLt symbol, CUDA/CUDNN/CUBLAS failure, CUDA out of memory) · [`71bdd741`](https://github.com/cluaiz/cluaiz/commit/71bdd741) · 2026-11-27
- Load CUDA runtime libraries by full path on Windows too and skip the CUDA provider when one does not open (decision unit-tested, not run on a GPU) · [`0a5e436f`](https://github.com/cluaiz/cluaiz/commit/0a5e436f) · 2026-11-27
- Link cuDNN parts under their full version so CUDA sessions find them on Linux · [`d8c0e62e`](https://github.com/cluaiz/cluaiz/commit/d8c0e62e) · 2026-11-27
- Cluaiz ingest makes vectors with a GGUF embedding model · [`3dd5cd14`](https://github.com/cluaiz/cluaiz/commit/3dd5cd14) · 2026-11-23
- Say why Gemini returned no speech audio · [`ab227e49`](https://github.com/cluaiz/cluaiz/commit/ab227e49) · 2026-11-26
- A provider model's context limits come from its provider, not the loaded local model · [`9034771a`](https://github.com/cluaiz/cluaiz/commit/9034771a) · 2026-11-29
- Office documents test calls extract, the function that replaced extract_with_assets · [`c1f02e37`](https://github.com/cluaiz/cluaiz/commit/c1f02e37) · 2026-11-30

**Updated**

- Remove chat.rs, an ONNX text-generation path no code called, and its KV field · [`c3976fd6`](https://github.com/cluaiz/cluaiz/commit/c3976fd6) · 2026-11-21

### CLI, logs and installer

**New**

- CLUAIZ_LOG_LEVEL sets the console log level, for a quieter serve · [`7af88864`](https://github.com/cluaiz/cluaiz/commit/7af88864) · 2026-11-26
- Log a llama.cpp abort and report it at the next start · [`16c2ceba`](https://github.com/cluaiz/cluaiz/commit/16c2ceba) · 2026-11-27
- Install the Cluaiz App with the Engine, asked once (yes after 15 s, CLUAIZ_APP=0 skips), checked and kept by SHA-256 · [`a3980093`](https://github.com/cluaiz/cluaiz/commit/a3980093) · 2026-11-29

**Fixed**

- Calibrate no longer crashes when it downloads the CUDA runtime · [`09b5113b`](https://github.com/cluaiz/cluaiz/commit/09b5113b) · 2026-11-27
- Log noise filter drops per-tensor, per-layer and per-node llama.cpp lines instead of every line with a dot · [`27654fce`](https://github.com/cluaiz/cluaiz/commit/27654fce) · 2026-11-22
- Warm up with the whole prompt as llama-bench does, so the first measured prompt run is not cold · [`5af4de6f`](https://github.com/cluaiz/cluaiz/commit/5af4de6f) · 2026-11-18
- Random prompt tokens from the C library's rand(), the stream llama-bench uses · [`83bd3add`](https://github.com/cluaiz/cluaiz/commit/83bd3add) · 2026-11-24
- Shorter App question, waits 30 seconds before yes · [`276a01f2`](https://github.com/cluaiz/cluaiz/commit/276a01f2) · 2026-11-29
- Remove the mascot from the installer banner · [`e2819a45`](https://github.com/cluaiz/cluaiz/commit/e2819a45) · 2026-11-16

### Docs tooling

**New**

- Generated index of every docs page and folder README, checked in CI · [`342292f6`](https://github.com/cluaiz/cluaiz/commit/342292f6) · 2026-11-25

**Fixed**

- A page or folder README without its name and description fails the docs check · [`f886e6b7`](https://github.com/cluaiz/cluaiz/commit/f886e6b7) · 2026-11-25
- Escape quotes in the chat reference front matter so the App API catalogue reads it · [`d9fd2e4a`](https://github.com/cluaiz/cluaiz/commit/d9fd2e4a) · 2026-11-25

### Build, CI and cleanup

**Fixed**

- Wave_b contracts turn on wayland-sys dlopen like the api crate, so they build on the Ubuntu runner without libwayland-client · [`f7b7e834`](https://github.com/cluaiz/cluaiz/commit/f7b7e834) · 2026-11-22
- The wave_b contract crate depends on cluaiz-core, which workspace.rs now uses for the home path · [`4af964a6`](https://github.com/cluaiz/cluaiz/commit/4af964a6) · 2026-11-25
- The docs check skips links into submodules, which CI does not check out · [`38ebd479`](https://github.com/cluaiz/cluaiz/commit/38ebd479) · 2026-11-25
- Link clang's runtime on macOS so @available in ggml-metal and ONNX Runtime CoreML resolves ___isPlatformVersionAtLeast · [`da4e0568`](https://github.com/cluaiz/cluaiz/commit/da4e0568) · 2026-11-30

**Updated**

- Smaller, same-speed release binary (thin LTO, one codegen unit, stripped symbols) · [`0c88da7d`](https://github.com/cluaiz/cluaiz/commit/0c88da7d) · 2026-11-18
- Windows ggml-base and CPU backends with clang + LLVM OpenMP, as llama.cpp's release · [`3c1f6fb3`](https://github.com/cluaiz/cluaiz/commit/3c1f6fb3) · 2026-11-23
- Check LLVM OpenMP files before the Windows core build · [`205b61aa`](https://github.com/cluaiz/cluaiz/commit/205b61aa) · 2026-11-24
- Make sure LLVM libomp is on the Windows runner · [`4610063b`](https://github.com/cluaiz/cluaiz/commit/4610063b) · 2026-11-27
- Always install LLVM 22.1.8 on Windows, the clang build.rs is tuned to · [`d5f57bbf`](https://github.com/cluaiz/cluaiz/commit/d5f57bbf) · 2026-11-27
- Rust-tests workflow runs cargo test for the crates that build without llama.cpp, and the CEP contracts · [`cd007b05`](https://github.com/cluaiz/cluaiz/commit/cd007b05) · 2026-11-21
- Run the real OS sandbox checks on macOS (sandbox-exec) and Ubuntu 24.04 (bubblewrap) runners · [`c9906d04`](https://github.com/cluaiz/cluaiz/commit/c9906d04) · 2026-11-22
- Remove the unused agents/src/mod.rs and distill_atma.py, untrack committed .pyc files, fix a stale path in a comment · [`a9a923e2`](https://github.com/cluaiz/cluaiz/commit/a9a923e2) · 2026-11-21
- Remove test_custom.rs (never compiled) and the unread benchmark_suite.json · [`d50a9db2`](https://github.com/cluaiz/cluaiz/commit/d50a9db2) · 2026-11-21
- Replace the mascot logo with the new fox head · [`ce4b5069`](https://github.com/cluaiz/cluaiz/commit/ce4b5069) · 2026-11-25
- New logo: the fox head with a thick dark outline · [`5ea9dc0e`](https://github.com/cluaiz/cluaiz/commit/5ea9dc0e) · 2026-11-26
- 0.2.0 alpha · [`d78ea6ae`](https://github.com/cluaiz/cluaiz/commit/d78ea6ae) · 2026-11-30
- The release page shows the changelog entry, links and install steps from .github/release-body.md; the full commit list stays in release-notes.md · [`f4725f91`](https://github.com/cluaiz/cluaiz/commit/f4725f91) · 2026-11-30
- ONNX GPU packs from Microsoft's signed NuGet packages with pinned SHA-256; publish only when every job passed · [`cd2a7d50`](https://github.com/cluaiz/cluaiz/commit/cd2a7d50) · 2026-11-30

### Docs

**release and ci** (3)

- Release notes and CHANGELOG cover every commit up to the macOS link fix · [`c6969ca9`](https://github.com/cluaiz/cluaiz/commit/c6969ca9) · 2026-11-30
- Release notes and CHANGELOG cover every commit up to the contributing guide · [`42e2906d`](https://github.com/cluaiz/cluaiz/commit/42e2906d) · 2026-11-30
- Workflows README names release-body.md as the release page text · [`bd73ae2a`](https://github.com/cluaiz/cluaiz/commit/bd73ae2a) · 2026-11-30

**release** (1)

- 0.2.0 release notes with every commit, and CHANGELOG.md · [`4e0d8a79`](https://github.com/cluaiz/cluaiz/commit/4e0d8a79) · 2026-11-30

**contributing** (1)

- How a change gets in; drop the pre-release wording and the pull request policy elsewhere; examples show 0.2.0 alpha · [`87f7ce8a`](https://github.com/cluaiz/cluaiz/commit/87f7ce8a) · 2026-11-30

**readme** (20)

- New headline and re-measured 26B MoE laptop result against llama.cpp (run 20) · [`bc824104`](https://github.com/cluaiz/cluaiz/commit/bc824104) · 2026-11-17
- Say agent execution is policy-checked with no OS sandbox; drop filesystem jail claim · [`ad75ced3`](https://github.com/cluaiz/cluaiz/commit/ad75ced3) · 2026-11-17
- Update SSD prefetch, CPU prompt gap, Windows build and OS sandbox facts · [`54269b26`](https://github.com/cluaiz/cluaiz/commit/54269b26) · 2026-11-24
- Link the index of all docs pages and folder READMEs · [`5a2a0c5a`](https://github.com/cluaiz/cluaiz/commit/5a2a0c5a) · 2026-11-25
- First-run and agent GIFs next to their commands · [`68732047`](https://github.com/cluaiz/cluaiz/commit/68732047) · 2026-11-25
- Shorter main README led by a capability GIF; benchmark tables, recovery and troubleshooting moved to docs pages · [`db14fbf7`](https://github.com/cluaiz/cluaiz/commit/db14fbf7) · 2026-11-25
- Remove the terminal tour GIF from the top · [`d55ca3e6`](https://github.com/cluaiz/cluaiz/commit/d55ca3e6) · 2026-11-25
- Engine opening written as a short slogan and three lines · [`8eee3b16`](https://github.com/cluaiz/cluaiz/commit/8eee3b16) · 2026-11-25
- Opening as a short verse of what the engine does; backends named in the speed section · [`47a59919`](https://github.com/cluaiz/cluaiz/commit/47a59919) · 2026-11-25
- Verse covers documents, app compatibility, platforms and the audit record · [`e55371d0`](https://github.com/cluaiz/cluaiz/commit/e55371d0) · 2026-11-25
- Opening as two left-aligned paragraphs, more technical, same capabilities · [`6c76e2cc`](https://github.com/cluaiz/cluaiz/commit/6c76e2cc) · 2026-11-25
- Catalogue model in quick start, agent shown by its GIF, OpenAI-only wording, planner reason with proof · [`08e46093`](https://github.com/cluaiz/cluaiz/commit/08e46093) · 2026-11-25
- Latest catalogue Qwen in quick start, Engine/App/Tools near the top, no old model names in the speed table · [`c5facae0`](https://github.com/cluaiz/cluaiz/commit/c5facae0) · 2026-11-25
- App and Tools as a short list; no Engine row inside the Engine README · [`a80cee68`](https://github.com/cluaiz/cluaiz/commit/a80cee68) · 2026-11-25
- Shorter slogan, and the GitHub social preview image · [`3044b7c7`](https://github.com/cluaiz/cluaiz/commit/3044b7c7) · 2026-11-25
- Drop the pre-release note; MoE larger than memory: 1.7-2.3x llama.cpp defaults, 1.2-1.4x with its cache (run 48) · [`601c7728`](https://github.com/cluaiz/cluaiz/commit/601c7728) · 2026-11-26
- Why Cluaiz before What you can do with it · [`b0bc1825`](https://github.com/cluaiz/cluaiz/commit/b0bc1825) · 2026-11-26
- Works with after What you can do with it · [`ed21f3ff`](https://github.com/cluaiz/cluaiz/commit/ed21f3ff) · 2026-11-26
- Show the run 48 SSD streaming result instead of the older laptop mmap run · [`c472ad7b`](https://github.com/cluaiz/cluaiz/commit/c472ad7b) · 2026-11-26
- Folder READMEs cover the 2026-11-27 changes · [`a92a1ec1`](https://github.com/cluaiz/cluaiz/commit/a92a1ec1) · 2026-11-27

**general** (19)

- Match the code on security and the OS sandbox, remove emoji headings, em-dashes and hype wording · [`ca21a473`](https://github.com/cluaiz/cluaiz/commit/ca21a473) · 2026-11-17
- Comments call the person who runs the Engine the user · [`236716e6`](https://github.com/cluaiz/cluaiz/commit/236716e6) · 2026-11-18
- Folder READMEs cover the registry timeout, sliding-window default pattern, margin key versions, load history and live load steps · [`018cbcfc`](https://github.com/cluaiz/cluaiz/commit/018cbcfc) · 2026-11-19
- Folder READMEs for the OS sandbox (execution, mcp, plugins, cmd, agent) and the request queues (runtime) match the code · [`33d63d41`](https://github.com/cluaiz/cluaiz/commit/33d63d41) · 2026-11-21
- Link and registry check, troubleshooting and first API request pages, journal-style images · [`f9da6cf4`](https://github.com/cluaiz/cluaiz/commit/f9da6cf4) · 2026-11-21
- Folder READMEs for developers: decisions, tests with numbers, failure handling, Pending · [`f16b4891`](https://github.com/cluaiz/cluaiz/commit/f16b4891) · 2026-11-21
- Figures redrawn in black and white as real diagrams, Coming from Ollama, terminal screen page, OS sandbox facts corrected, OpenAI extra_body · [`e12443c0`](https://github.com/cluaiz/cluaiz/commit/e12443c0) · 2026-11-21
- Agents, llama and chat reference lines after runs 73, 76 and 78 · [`c68f3e8b`](https://github.com/cluaiz/cluaiz/commit/c68f3e8b) · 2026-11-25
- Name and description on every docs page and folder README · [`4b5204c0`](https://github.com/cluaiz/cluaiz/commit/4b5204c0) · 2026-11-25
- Correct the lines left wrong by the run 73 to 78 fixes · [`5fcc2ff2`](https://github.com/cluaiz/cluaiz/commit/5fcc2ff2) · 2026-11-25
- Folder READMEs open with what the folder does, plain titles, no diagram that repeats its image · [`f02cfa74`](https://github.com/cluaiz/cluaiz/commit/f02cfa74) · 2026-11-25
- Plain section names in folder READMEs and their reasons gathered in decisions tables · [`c4efd2b2`](https://github.com/cluaiz/cluaiz/commit/c4efd2b2) · 2026-11-25
- Clearer openings for the llama and API READMEs, a stale grammar line fixed, a repeated image removed · [`5fa7cdc5`](https://github.com/cluaiz/cluaiz/commit/5fa7cdc5) · 2026-11-25
- Plain wording instead of hype words on the download and embeddings pages · [`30dc3a38`](https://github.com/cluaiz/cluaiz/commit/30dc3a38) · 2026-11-25
- Plain summaries and topic indexes for the llama, API and context-runtime READMEs · [`9355f1c7`](https://github.com/cluaiz/cluaiz/commit/9355f1c7) · 2026-11-25
- A plain first sentence for eleven folder READMEs · [`79b8a414`](https://github.com/cluaiz/cluaiz/commit/79b8a414) · 2026-11-25
- Website menu by reader path (start, use, build, API reference, deploy, internals), with the tool calling page · [`87a45ab0`](https://github.com/cluaiz/cluaiz/commit/87a45ab0) · 2026-11-25
- Remove the three April 2026 CLI design drafts that no longer describe the program · [`07810bf0`](https://github.com/cluaiz/cluaiz/commit/07810bf0) · 2026-11-25
- Fix lines that no longer match the code; delete_model page · [`96fbf4ca`](https://github.com/cluaiz/cluaiz/commit/96fbf4ca) · 2026-11-27

**test** (6)

- Add runs 15-19 to the index and qualify the split prompt result · [`aa514c94`](https://github.com/cluaiz/cluaiz/commit/aa514c94) · 2026-11-16
- Commit ids in run records follow the rewritten history · [`921f2579`](https://github.com/cluaiz/cluaiz/commit/921f2579) · 2026-11-20
- CI row says rust-tests.yml runs and passed, CEP README links the public reference, BENCHMARKS has runs 2, 6, 14 and the Mac run · [`b7d29c83`](https://github.com/cluaiz/cluaiz/commit/b7d29c83) · 2026-11-22
- Every test written up in test/benchmarks, one file per test type, latest only; run folders keep raw logs; outdated runs removed · [`4922a8a3`](https://github.com/cluaiz/cluaiz/commit/4922a8a3) · 2026-11-26
- Keep only current results; drop superseded runs and before-the-fix numbers everywhere, shared probe scripts in test/cloud/remote/probes · [`8c63e8cf`](https://github.com/cluaiz/cluaiz/commit/8c63e8cf) · 2026-11-26
- Run 6 glibc 2.38 is the installer text of that day; 2.39 since 9df63744 · [`ef7a7cbb`](https://github.com/cluaiz/cluaiz/commit/ef7a7cbb) · 2026-11-27

**api** (5)

- Reasoning_effort budgets as the code computes them (share of the room, caps, numbers); max_tokens limits the answer, not thinking · [`95e15618`](https://github.com/cluaiz/cluaiz/commit/95e15618) · 2026-11-21
- Max_completion_tokens' allowed value is valid YAML again; the App's doc sync stopped on it and npm run dev failed · [`f94ffa00`](https://github.com/cluaiz/cluaiz/commit/f94ffa00) · 2026-11-22
- Chat pipeline README in the readme-docs shape and a tool calling page · [`d37cab8f`](https://github.com/cluaiz/cluaiz/commit/d37cab8f) · 2026-11-25
- Delete_model front matter parses as YAML (no backslash escape) · [`5871ac57`](https://github.com/cluaiz/cluaiz/commit/5871ac57) · 2026-11-27
- README holds current reference only; dated logs point to test/benchmarks · [`63cca87e`](https://github.com/cluaiz/cluaiz/commit/63cca87e) · 2026-11-27

**engine** (3)

- How host, port and API tokens work (network access and bearer tokens) · [`75e09670`](https://github.com/cluaiz/cluaiz/commit/75e09670) · 2026-11-20
- Tool calling page uses the same metadata comment as every other page · [`aa63984b`](https://github.com/cluaiz/cluaiz/commit/aa63984b) · 2026-11-25
- Plain openings for the planner, runtime, core, models, media and ONNX speech READMEs · [`33b0a069`](https://github.com/cluaiz/cluaiz/commit/33b0a069) · 2026-11-25

**ssd** (3)

- Run 44, the prefetch slowdown was not disk thrashing (0.74 GB read), cause open · [`2696f6f1`](https://github.com/cluaiz/cluaiz/commit/2696f6f1) · 2026-11-23
- Runs 43 and 45, the MoE cache is upstream llama.cpp; llama.cpp side ran without it · [`03de2c96`](https://github.com/cluaiz/cluaiz/commit/03de2c96) · 2026-11-23
- Add expert prefetch results and fix the not-built section · [`301a629e`](https://github.com/cluaiz/cluaiz/commit/301a629e) · 2026-11-24

**get-started** (3)

- First-run terminal GIF recorded with VHS, and its script · [`1ffea2b1`](https://github.com/cluaiz/cluaiz/commit/1ffea2b1) · 2026-11-25
- Status and first API request GIFs · [`1eed60bf`](https://github.com/cluaiz/cluaiz/commit/1eed60bf) · 2026-11-25
- Plain quickstart and welcome headings · [`903aff00`](https://github.com/cluaiz/cluaiz/commit/903aff00) · 2026-11-25

**llama** (2)

- MTP section with decisions, measurements, failure handling, sources and pending work · [`f8b5f64d`](https://github.com/cluaiz/cluaiz/commit/f8b5f64d) · 2026-11-19
- Why Cluaiz was slower than llama.cpp on Windows, and the boundary with llama.cpp · [`19c77783`](https://github.com/cluaiz/cluaiz/commit/19c77783) · 2026-11-23

**cmd** (2)

- Bench --mtp-compare compares off, on and auto and stores the result Auto uses · [`e114cc07`](https://github.com/cluaiz/cluaiz/commit/e114cc07) · 2026-11-20
- Coding agent GIF, a file written and run · [`3a4a6488`](https://github.com/cluaiz/cluaiz/commit/3a4a6488) · 2026-11-25

**cep** (2)

- 19 method pages follow the reference template · [`f710de9e`](https://github.com/cluaiz/cluaiz/commit/f710de9e) · 2026-11-22
- Regenerate the CEP reference: models.unload, and provider fields that had drifted · [`1d18cf72`](https://github.com/cluaiz/cluaiz/commit/1d18cf72) · 2026-11-26

**architecture** (1)

- WebAssembly plugins are built, one shared tool loop, no OS sandbox for agent commands · [`d2ba61b2`](https://github.com/cluaiz/cluaiz/commit/d2ba61b2) · 2026-11-17

**plan** (1)

- Planner comments state the rule, not who asked for it · [`4ce7be5a`](https://github.com/cluaiz/cluaiz/commit/4ce7be5a) · 2026-11-18

**chat** (1)

- Usage comment names the setting, not a person · [`002d4282`](https://github.com/cluaiz/cluaiz/commit/002d4282) · 2026-11-18

**agents** (1)

- OS sandbox passes 9 of 9 real checks on the GitHub macOS and Ubuntu runners · [`d8d7a944`](https://github.com/cluaiz/cluaiz/commit/d8d7a944) · 2026-11-22

**notes** (1)

- Notes.move page in the shared reference layout, with Python and JavaScript examples · [`cca1ef84`](https://github.com/cluaiz/cluaiz/commit/cca1ef84) · 2026-11-22

**cloud** (1)

- Run 40 charts (memory, speed, Docker, 4 GB vs 8 GB, every test) with their scripts, placed in the blog draft · [`19098dc3`](https://github.com/cluaiz/cluaiz/commit/19098dc3) · 2026-11-22

**runtime** (1)

- Explain the size of a saved chat KV (93 MB for 4,667 positions is intended) · [`5992b946`](https://github.com/cluaiz/cluaiz/commit/5992b946) · 2026-11-24

**reference** (1)

- One page with every Engine feature, its status, source and proof run · [`3fd0d0df`](https://github.com/cluaiz/cluaiz/commit/3fd0d0df) · 2026-11-25

**benchmarks** (1)

- Test/benchmarks with one file per test type, latest results only · [`877b0ea0`](https://github.com/cluaiz/cluaiz/commit/877b0ea0) · 2026-11-26

**notices** (1)

- Third-party notices match what the packages ship (DirectML, CUDA packs, Wasmtime, Oniguruma; ONNX Runtime is MIT; LMDB removed) · [`4086d2b4`](https://github.com/cluaiz/cluaiz/commit/4086d2b4) · 2026-11-26

**features** (1)

- Rows for the 2026-11-27 Engine changes · [`ea6d62b0`](https://github.com/cluaiz/cluaiz/commit/ea6d62b0) · 2026-11-27

**media** (1)

- Scanned PDFs read by a vision model, PDFium downloaded on first use, no OCR pack · [`22191db2`](https://github.com/cluaiz/cluaiz/commit/22191db2) · 2026-11-27

### Tests and test runs

**cloud** (32)

- Run 32, OpenAI request fields on a local model · [`f1961b85`](https://github.com/cluaiz/cluaiz/commit/f1961b85) · 2026-11-21
- Run 33, Ollama-format requests to the Engine · [`f3124edb`](https://github.com/cluaiz/cluaiz/commit/f3124edb) · 2026-11-21
- Run 26 VPS load smoke (Cluaiz, llama.cpp, Ollama next to a web app) with its summary; run 38 rechecks its two Cluaiz problems on the current code · [`2ae462e3`](https://github.com/cluaiz/cluaiz/commit/2ae462e3) · 2026-11-21
- Run 39, Qwen3 0.6B tool calls with 5 tools: 27/40 correct with thinking off (8 invented answers), 34/40 with thinking on · [`046440e4`](https://github.com/cluaiz/cluaiz/commit/046440e4) · 2026-11-21
- Run 26 full data (ramps, 1-hour soaks, Docker); summary rewritten: the host's 40% CPU cap, not Cluaiz, made the 2.6x · [`274b8475`](https://github.com/cluaiz/cluaiz/commit/274b8475) · 2026-11-21
- Run 26 README with the conclusion, what went well and what to fix; Docker llama.cpp stage data added · [`8eb248b7`](https://github.com/cluaiz/cluaiz/commit/8eb248b7) · 2026-11-21
- Run40.sh reruns run 26 with engines interleaved; the harness saves answer texts and the Cluaiz commit · [`b8ef5f64`](https://github.com/cluaiz/cluaiz/commit/b8ef5f64) · 2026-11-21
- Run 41, the OS sandbox on GitHub's macOS and Ubuntu runners: logs, both runs, 9 of 9 after the toolchain-root fix · [`dc7860e9`](https://github.com/cluaiz/cluaiz/commit/dc7860e9) · 2026-11-22
- Run 40, Cluaiz and Ollama on 4 GB and 8 GB Linux next to a Node.js website with 20 users; W4/W5 no refusals; run 26 problems rechecked · [`4c72507d`](https://github.com/cluaiz/cluaiz/commit/4c72507d) · 2026-11-22
- Run 40 README compares every small-server measurement (runs 15-40) by angle, with where Cluaiz sits; blog draft on running AI next to an app on a VPS · [`439775c1`](https://github.com/cluaiz/cluaiz/commit/439775c1) · 2026-11-22
- Run 40 README shows where the 4-at-once gap is: same model time, Cluaiz holds the slot for the whole request, Ollama overlaps about 0.19 s; Mac note corrected · [`af924d92`](https://github.com/cluaiz/cluaiz/commit/af924d92) · 2026-11-22
- Run 40 token counts: Cluaiz's 10 tokens match its own engine log; the engines produced different token sequences for the same JSON text · [`d3e1b26b`](https://github.com/cluaiz/cluaiz/commit/d3e1b26b) · 2026-11-22
- Run 40 4-at-once gap traced to the prompt cache: Ollama's llama-server reuses 41-50 prompt tokens, Cluaiz always 34, same prompt speed · [`6d489f1a`](https://github.com/cluaiz/cluaiz/commit/6d489f1a) · 2026-11-22
- Run 40 4-at-once gap: llama-server's RAM prompt cache reused whole earlier prompts because the test repeats its tickets; Cluaiz compares only with the last prompt · [`6afa4236`](https://github.com/cluaiz/cluaiz/commit/6afa4236) · 2026-11-22
- Run 40 README explains the prompt-cache gap in Angle 2 (whole earlier prompts reused by llama-server's RAM cache) · [`fe34ed2a`](https://github.com/cluaiz/cluaiz/commit/fe34ed2a) · 2026-11-22
- Run 40 SUMMARY points to the prompt-cache cause of the 4-at-once gap · [`1e569454`](https://github.com/cluaiz/cluaiz/commit/1e569454) · 2026-11-22
- L4 script for the expert prefetch speed proof against official llama.cpp, written and not run · [`0dfc12cf`](https://github.com/cluaiz/cluaiz/commit/0dfc12cf) · 2026-11-22
- Run 49, release end-to-end check on the Windows laptop · [`f38411a8`](https://github.com/cluaiz/cluaiz/commit/f38411a8) · 2026-11-23
- Run 50, image requests on a 4 GB GPU before and after the projector VRAM fix · [`955c815c`](https://github.com/cluaiz/cluaiz/commit/955c815c) · 2026-11-23
- Run 51, workflow acceptance through the App web build with an isolated Engine · [`a1f1303c`](https://github.com/cluaiz/cluaiz/commit/a1f1303c) · 2026-11-23
- Run 57, Ollama generate, long prompt and chat KV size before and after · [`bf3d28d5`](https://github.com/cluaiz/cluaiz/commit/bf3d28d5) · 2026-11-24
- Extend small-model tool-call probe · [`895a11a1`](https://github.com/cluaiz/cluaiz/commit/895a11a1) · 2026-11-24
- Run 63 and run 64 summaries · [`a7d26d2f`](https://github.com/cluaiz/cluaiz/commit/a7d26d2f) · 2026-11-24
- Run 78 max_tokens budget across the tool loop · [`4d589483`](https://github.com/cluaiz/cluaiz/commit/4d589483) · 2026-11-25
- Record partial small-model tool-count matrix · [`320c6afb`](https://github.com/cluaiz/cluaiz/commit/320c6afb) · 2026-11-25
- Run 72 Linux release build, e2e and two-hour soak · [`c603ccf7`](https://github.com/cluaiz/cluaiz/commit/c603ccf7) · 2026-11-26
- Run 79 live check of loaded tools on image steps · [`91a31db2`](https://github.com/cluaiz/cluaiz/commit/91a31db2) · 2026-11-26
- Run 80 JSON schema with tools, the call-or-JSON grammar off and on · [`a33aaddd`](https://github.com/cluaiz/cluaiz/commit/a33aaddd) · 2026-11-26
- Run 81 repeat guard with Llama 3.2 3B in run 77's setup B · [`c74cf1ab`](https://github.com/cluaiz/cluaiz/commit/c74cf1ab) · 2026-11-26
- Run 77 adds SmolLM3 on/off and one Qwen3.5 0.8B pass · [`4b7eb4b9`](https://github.com/cluaiz/cluaiz/commit/4b7eb4b9) · 2026-11-26
- Run 75 pp2048 gap with pp2048 alone and a page-cache snapshot · [`a10f7728`](https://github.com/cluaiz/cluaiz/commit/a10f7728) · 2026-11-26
- Record runs 74, 75, 77 (L4 cells), 83 and 84 with summaries and raw output · [`3af6c857`](https://github.com/cluaiz/cluaiz/commit/3af6c857) · 2026-11-27

**ssd** (13)

- Laptop prefetch A/B script, run 20 repeated with the MoE cache and the expert prefetch, format-checked on OLMoE · [`e2da32d2`](https://github.com/cluaiz/cluaiz/commit/e2da32d2) · 2026-11-23
- Run 42, laptop prefetch A/B on Gemma 4 26B A4B, cache and prefetch did not run on a 4 GB GPU · [`60ab3cf1`](https://github.com/cluaiz/cluaiz/commit/60ab3cf1) · 2026-11-23
- Run 44, laptop with little free RAM, expert prefetch ran and was slower · [`0ff1fee6`](https://github.com/cluaiz/cluaiz/commit/0ff1fee6) · 2026-11-23
- Run 43, run 23 case G on the L4 with the MoE cache and the expert prefetch, prefetch 1.27-1.43x over cache only · [`00a20745`](https://github.com/cluaiz/cluaiz/commit/00a20745) · 2026-11-23
- Run 46, laptop check of the prefetch Auto rule, run 44 shape not rebuilt (no MoE cache given) · [`746fd6d0`](https://github.com/cluaiz/cluaiz/commit/746fd6d0) · 2026-11-23
- Run 45, prompt processing on the L4 case G shape, one load each: pp4096 equal, pp512/pp2048 about 10% behind · [`66e1057a`](https://github.com/cluaiz/cluaiz/commit/66e1057a) · 2026-11-23
- Run 48, fair baselines on the L4 case G shape: prefetch 1.21-1.43x llama.cpp with its MoE cache, pp gap not the cache · [`7561c731`](https://github.com/cluaiz/cluaiz/commit/7561c731) · 2026-11-24
- Run 60, Windows PrefetchVirtualMemory cost on resident pages and the ask-once replay · [`4ca8ffb9`](https://github.com/cluaiz/cluaiz/commit/4ca8ffb9) · 2026-11-24
- Run 61, load-prefetch skip on the laptop: load 8.0 -> 4.3 s, 7-12x slower prompts at 0 MiB free RAM · [`4e7dd6e6`](https://github.com/cluaiz/cluaiz/commit/4e7dd6e6) · 2026-11-24
- Run 59, pp gap on the L4 shape: the bench token stream, pp512 0.89x -> 0.98x of llama-bench · [`03e13e05`](https://github.com/cluaiz/cluaiz/commit/03e13e05) · 2026-11-24
- Run 63, five more pp2048 rounds on run 59's L4 shape: Cluaiz 0.86x of llama-bench by median, slower in 4 of 5 · [`8fc32a21`](https://github.com/cluaiz/cluaiz/commit/8fc32a21) · 2026-11-24
- Run 71, pp2048 gap A/B on the L4: batch, context and load warmup do not close it; CLUAIZ_MTP=off checked · [`12d9157c`](https://github.com/cluaiz/cluaiz/commit/12d9157c) · 2026-11-24
- Run 71 summary · [`7498b6b4`](https://github.com/cluaiz/cluaiz/commit/7498b6b4) · 2026-11-24

**chat** (9)

- Run 68, tools on image requests and response_format / grammar / tool_choice with tools, before and after · [`d2aae6c0`](https://github.com/cluaiz/cluaiz/commit/d2aae6c0) · 2026-11-24
- Run 68 summary · [`47a398d2`](https://github.com/cluaiz/cluaiz/commit/47a398d2) · 2026-11-24
- Run 69, tools and response_format with streaming, thinking and audio · [`39aaad95`](https://github.com/cluaiz/cluaiz/commit/39aaad95) · 2026-11-24
- Run 69 summary · [`0f0cdafc`](https://github.com/cluaiz/cluaiz/commit/0f0cdafc) · 2026-11-24
- Run 70, final answer without tools at the tool step or repeat limit, before and after · [`c2419541`](https://github.com/cluaiz/cluaiz/commit/c2419541) · 2026-11-24
- Run 70 summary · [`97ce0ecc`](https://github.com/cluaiz/cluaiz/commit/97ce0ecc) · 2026-11-24
- Run 73, final answer in the terminal agent, cut tool calls, MTP log, response_format with tools, tool_choice on media and none, before and after · [`3ea851f4`](https://github.com/cluaiz/cluaiz/commit/3ea851f4) · 2026-11-25
- Run 73 summary · [`5c2eeeea`](https://github.com/cluaiz/cluaiz/commit/5c2eeeea) · 2026-11-25
- Run 76, media before text on image requests with installed tools, before and after · [`f8d6b4b2`](https://github.com/cluaiz/cluaiz/commit/f8d6b4b2) · 2026-11-25

**release** (5)

- Add isolated replayable Engine soak client · [`75fd1f69`](https://github.com/cluaiz/cluaiz/commit/75fd1f69) · 2026-11-23
- Record run 52 partial soak evidence · [`d7673f75`](https://github.com/cluaiz/cluaiz/commit/d7673f75) · 2026-11-23
- Record run 53 API and CLI checks · [`c03e9c21`](https://github.com/cluaiz/cluaiz/commit/c03e9c21) · 2026-11-23
- Sample RAM natively and pace soak restarts · [`fca4c213`](https://github.com/cluaiz/cluaiz/commit/fca4c213) · 2026-11-24
- Record run 55 soak readiness · [`ac3d7d68`](https://github.com/cluaiz/cluaiz/commit/ac3d7d68) · 2026-11-24

**llama** (3)

- Record run 22, MTP on a 4 GB laptop GPU · [`07c039e8`](https://github.com/cluaiz/cluaiz/commit/07c039e8) · 2026-11-19
- Record run 23, MTP off and on in every placement on an L4 and the laptop · [`b46c58d2`](https://github.com/cluaiz/cluaiz/commit/b46c58d2) · 2026-11-20
- Record run 24, MTP Auto against off and on on an L4 · [`a5f25e09`](https://github.com/cluaiz/cluaiz/commit/a5f25e09) · 2026-11-20

**api** (3)

- Run 65, json schema and grammar enforcement check · [`0f2e71fa`](https://github.com/cluaiz/cluaiz/commit/0f2e71fa) · 2026-11-24
- Run 65 summary · [`2353cba8`](https://github.com/cluaiz/cluaiz/commit/2353cba8) · 2026-11-24
- Run 78 summary · [`fc7679b5`](https://github.com/cluaiz/cluaiz/commit/fc7679b5) · 2026-11-25

**bench** (2)

- Run 47, Windows laptop speed gap against llama-bench, CPU backend toolchain swap tests · [`b7fd94c2`](https://github.com/cluaiz/cluaiz/commit/b7fd94c2) · 2026-11-23
- Run 54, Windows CPU backends from clang + LLVM OpenMP against MSVC and llama-bench · [`a8c4aefe`](https://github.com/cluaiz/cluaiz/commit/a8c4aefe) · 2026-11-23

**vps** (2)

- Run 66, cpu priority for the engine next to a website · [`119f634e`](https://github.com/cluaiz/cluaiz/commit/119f634e) · 2026-11-24
- Run 66 summary · [`730c3f79`](https://github.com/cluaiz/cluaiz/commit/730c3f79) · 2026-11-24

**plan** (1)

- Placement rules across GPU sizes, model types and free RAM · [`ed06e2d2`](https://github.com/cluaiz/cluaiz/commit/ed06e2d2) · 2026-11-18

**general** (1)

- Scripts default to a test server on port 8011 and its home, never a developer's own; current plugin ids (rank, web-search) · [`3b526db5`](https://github.com/cluaiz/cluaiz/commit/3b526db5) · 2026-11-21

**cep** (1)

- Wave_b contracts green again: seven workspace methods by name, paths compared without the Windows verbatim prefix · [`81bf8125`](https://github.com/cluaiz/cluaiz/commit/81bf8125) · 2026-11-21

**os-sandbox** (1)

- Each real-machine check gets its own folder; the git check removed the folder the other test was still using, so both failed on macOS and Ubuntu · [`6ce96875`](https://github.com/cluaiz/cluaiz/commit/6ce96875) · 2026-11-22

**security** (1)

- Remove_token by index, full key and masked suffix, and the slot getters' fallback order · [`41e95de3`](https://github.com/cluaiz/cluaiz/commit/41e95de3) · 2026-11-22

**workflow** (1)

- Record run 56 Engine logic and trigger checks · [`7cabde91`](https://github.com/cluaiz/cluaiz/commit/7cabde91) · 2026-11-24

**ollama** (1)

- Run 62 summary · [`89b0bffc`](https://github.com/cluaiz/cluaiz/commit/89b0bffc) · 2026-11-24

**vision** (1)

- Run 64, image + tool hint layouts on the L4: red 30/30, no tool call on image requests (0/20) · [`6ca421f9`](https://github.com/cluaiz/cluaiz/commit/6ca421f9) · 2026-11-24

**automation** (1)

- Check the wait is not run time without a fixed ceiling · [`e94adb7e`](https://github.com/cluaiz/cluaiz/commit/e94adb7e) · 2026-11-26

**cmd** (1)

- Clap parse tests for cluaiz mcp add · [`4893e66f`](https://github.com/cluaiz/cluaiz/commit/4893e66f) · 2026-11-27

Found a bug? Open an issue with the output of `cluaiz --version` and `cluaiz status`.
