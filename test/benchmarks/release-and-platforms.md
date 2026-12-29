# Release builds on every platform: install, features, end-to-end, soak

## Answer

| Area | Latest result | Run |
|---|---|---|
| Engine 0.4.0 with storage usage and the bin (d316caf5; Windows and NVIDIA L4: f5f40afb), Linux, Windows and NVIDIA L4 | tests 1773 passed on Linux, 1770 on Windows, 0 failed; live checks 37 / 37 on the GPU, 35 / 35 on Linux, 32 / 33 on Windows; a model and a chat put back from the bin work again without a restart, 18 / 18 on each; Recycle Bin of Windows 11 / 11; 15192 mixed requests in six minutes on the GPU, 0 failed; upgrade from 0.3.0 35 / 35 | [192](../cloud/runs/2026-12-29-run192-engine040-storage/SUMMARY.md) |
| Engine 0.4.0 before the release (69bd966d; NVIDIA L4: 37fb9632), Linux, Windows and NVIDIA L4 | tests 1705 passed, 0 failed on each of Linux and Windows; live checks 37 / 37 on the GPU, 35 / 35 on Linux, 32 / 33 on Windows (a wrong answer of a 0.6B model, the same in 0.3.0); 14143 mixed requests in six minutes on the GPU, 0 failed; upgrade from 0.3.0 35 / 35, API keys and login kept; from 0.2.0 29 / 29, login kept, new API keys needed | [191](../cloud/runs/2026-12-28-run191-engine040-release/SUMMARY.md) |
| Exceptions of llama.cpp and the speech/chat lock circle, Linux and Windows without a GPU (branch `fix/foreign-exception-abort`, against main 96dc2e84) | a throwing library ended the process 30 / 30 and 18 / 18 times before, 0 after, next request right 60 / 60; speech, recognition and chat at once hung in 4 / 4 runs before, 0 of 60 rounds after; tests 1167 and 1168 passed, 0 failed | [187](../cloud/runs/2026-12-27-run187-foreign-exceptions/SUMMARY.md) |
| Exceptions of llama.cpp while a state is saved or loaded, in MTP calls and while a model is unloaded, Linux without a GPU (branch `fix/foreign-exception-state`, against d55a5fd0) | a throwing library ended the process in 31 of 31 throws before (calls without a guard), 0 of 31 after; the next request right 38 of 38; tests of four crates 621 passed, 0 failed | [189](../cloud/runs/2026-12-27-run189-state-mtp-unload/SUMMARY.md) |
| [Windows working tree](#run-138) | 619 passed, 31 ignored across five packages | 138 |
| Non-GPU release checks for 0.3.0 beta on a 4-vCPU CPU VM (main 18841d16 and branch `feat/key-security`): CEP contract, every registry tool, every CLI command, queue and slots, 30-minute soak, embeddings, sessions, orgs and roles, usage, backup and restore, API key security | CEP 18 / 18 (171 methods); tools 67 / 70 (`browser`: Chrome does not start on the VM); CLI 146 / 147 (`model set-chat` takes a model that is not installed); soak 207 requests, 0 errors, RSS 1,618-1,622 MB; embeddings 20 / 20; orgs 29 / 29; ops 13 / 13; key security 40 / 41 (no `bad_key_burst` when the failed-auth limit is below the alert level) | [114](../cloud/runs/2026-12-07-run114-release-cpu/SUMMARY.md) |
| Release 0.2.0 on the Windows laptop (RTX 3050 4 GB): one-command install into a separate folder, 4 models, chat, speech, transcription, embeddings, mixed rounds, a flow | install 135 s, 4 / 4 packs checksum OK; checks 17 / 17 twice; chat 38-40 t/s after a restart; flow run and logs pass; a `"y"` piped from PowerShell 5.1 into `flow save` was refused (fixed after this run) | 88 |
| Release 0.2.0 on a fresh 16 GB L4 VM (Ubuntu 24.04): one-command install, 3 chat models, ONNX and GGUF speech, transcription, embeddings, mixed rounds, a flow | install 40 s, 4 / 4 packs checksum OK; checks 35 / 35; flow validate, save, run and logs pass; ONNX on CUDA after the first calls | 87 |
| Linux release build (Debian 13, CUDA, L4): end-to-end and 2-hour soak | HTTP 40 / 41 (`chat_vision` text first, fixed in run 76), tools 8 / 8, CEP 8 / 8, MCP 14 / 14; soak 210 / 249 (`max_tokens` fixed in run 78, `long_input` 180 s timeouts under load) | 72 |
| Release API, CLI, tools and media matrix (Windows) | API 29 / 30 (Ollama generate, fixed in run 57); video needs the native media pack | 53 |
| Release end-to-end on the Windows laptop | 3 bugs fixed; vision VRAM issue fixed in run 50 | 49 |
| 1 vCPU / 3.8 GB VPS, deep test with a resource log | 9 chat models, speech, load, agent, flows; 2 CLI timeouts on a busy 1 vCPU | 19 |
| 1 vCPU VPS features | 16 / 17 feature checks | 18 |
| Linux L4 release v0.1.0 | features and journeys pass | 8 |
| Linux CPU release v0.1.0 | features and journeys pass; `flow draft` needs more than 4096 context | 7 |
| MacBook Air M5 16 GB, release v0.1.0 | installs and chats at plain llama.cpp's speed for the same settings | Mac M5 |
| Install and CPU runs on clean machines: Linux x64 / ARM64, Windows Server, macOS | every supported system installed and answered (tg128 2.1-23.9 t/s); glibc below 2.38 stopped with a message (the installer asks for 2.39 since commit 9df63744, 2026-11-10; no symbol dump recorded) | 6 |

Below: every current run of this test type, newest first, in full.

## Run 133 (2026-12-12): Windows post-merge Engine check

Local Engine main at `16e7508d`. Cargo 1.96.0, isolated CLUAIZ_HOME, port 8011 and the existing shared Cargo target. Machine and dependency details are in setup.json. No model or provider was used.

- `cargo build -p cmd` stopped in llama.cpp's CMake C compiler check, exit 101. A dedicated temporary directory addressed the first linker temp-file error. The exact manifest-matched cached ONNX package addressed the DNS download error. Two later attempts stopped at `LNK1101: incorrect MSPDB140.DLL version`, including the attempt with MSBuild node reuse disabled and a separate symbol-server endpoint.
- `cargo test --workspace` did not start. The fallback `cargo test -p cluaiz-agents` compiled. Its library run reported failures and three terminal tests running beyond 60 seconds. The owned test process tree was stopped without a final Cargo summary.
- The same library test executable, with temporary folders outside the repository, passed 103 storage tests (0 failed, 1 ignored, 21.09s) and 28 workspace tests (0 failed, 0 ignored, 6.64s). Workspace tests that failed in the broad run passed in the filtered run. These filters do not establish full crate or live Engine acceptance.

### Windows linker follow-up

A one-file C probe compiled on both hosts. For the same host-specific object file,
the HostX86 linker returned 1101 with `/DEBUG` and 0 with `/DEBUG:NONE`.
The HostX64 linker returned 0 with both flags. Putting either host directory
first on PATH produced the same outcome. The Visual Studio CMake generator
still used HostX86 with `-T host=x64` and with `PreferredToolArchitecture=x64`
in this environment. Both configure attempts returned 1.

The same scratch CMake project configured and built in Debug with exit 0
when its process received `_LINK_=/DEBUG:NONE /INCREMENTAL:NO`. This sets the
linker options for the build process and was verified only on the scratch project.
Run 133 did not finish the Engine rebuild or workspace tests. Free disk space
at the start of this follow-up was 0.86 GiB. See linker-matrix.txt and the
cmake-*.txt logs in Run 133.

### Build cache cleanup and CUDA handoff

Removed 256 old, untracked Cargo incremental-cache directories from the
cluaiz-keys debug target. Eleven newer incremental directories, executable
builds and release targets were kept. Free space rose from 883,957,760 bytes
to 16,556,187,648 bytes, a gain of 15,672,229,888 bytes. The run contains the
cleanup script and its directory inventory in cleanup.txt.

The Engine build started again on main with the verified process-local PDB
flags and the manifest-matched cached ONNX package. CMake progressed to CUDA
compiler detection. The CUDA check waited on an NVCC child cmd.exe running a
Visual Studio vcpkg PowerShell initialization. The owned process tree was
stopped. A one-file CUDA compile with the local MSVC environment failed twice
with exit 5 and no object file. NVCC reported cl.exe status 0xC0000005
(ACCESS_VIOLATION) both with automatic host lookup and an explicit HostX64
compiler. The cause inside cl.exe is unknown. Run 133 ended before the build or full workspace
tests finished. No Engine source or toolchain installation was changed.

Raw outputs and the two filtered test probes are in [Run 133](../cloud/runs/2026-12-12-run133-post-merge-engine/).

<a id="run-88"></a>

## Run 88 (2026-12-01)

#### Setup

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, NVIDIA RTX 3050 Laptop 4 GB (compute 8.9), driver 610.47; CUDA Toolkit 13.2 is installed and on the machine PATH |
| Release | `v0.2.0`, installed with the published `install.ps1` (`CLUAIZ_APP=0`, `CLUAIZ_INSTALL_DIR` in a temporary folder, GPU packs chosen by the installer) |
| Server | `CLUAIZ_HOME` in the same temporary folder, port 8011; the existing `~/.cluaiz` and the user PATH were checked unchanged after the run |
| Scripts | `test/cloud/remote/checks.py` (unchanged, 17 checks), `repeat_speech.py` and `run88-two-step.flow.yaml` (in the run folder) |

#### Results

| Check | Result |
|---|---|
| Install | 135 s; core, `llama-cuda13`, `cudart13`, `onnx-cuda13`: 4 / 4 checksum OK; `cluaiz --version`: `cluaiz 0.2.0 (alpha)` |
| Pulls | Qwen3 4B Q4_K_M, BGE-M3 Q8_0, Kokoro uint8, Whisper large-v3-turbo int8: 4 / 4 exit 0 |
| Checks, first server | 17 / 17 ("failed 0 of 17"); chat Hybrid (25 layers on the GPU, 8,192 context), generation 19.6 t/s short and 14.6 t/s long prompt |
| Checks, after a restart | 17 / 17; chat GpuOnly (5,120 context), generation 39.8 t/s short and 38.2 t/s long prompt, 33.8-39.4 t/s in mixed rounds |
| Speech | Whisper turns the Kokoro audio back into "Rivers carry water to the sea."; after the restart both run on the ONNX CUDA provider (warm: TTS 0.54 s, STT 5.53 s) and move to the CPU when chat needs the GPU |
| Automation | `flow validate`, `save`, `run` (2 steps, set + ask, succeeded in 1,070 ms) and `logs` pass; `"y" \| cluaiz flow save` from Windows PowerShell 5.1 was refused with "the permissions were not allowed" |

The refused save: PowerShell 5.1 sends `EF BB BF 79 0D 0A` (a byte order mark, then `y`), and the prompt only
trimmed spaces. The prompt now drops the mark (`cmd/src/cli/flow.rs`, `said_yes`, with a unit test); the same
save through `cmd /c "echo y| ..."` passed in this run.

On the first ONNX use the Engine downloaded cuDNN 9 (322 MB) into `CLUAIZ_HOME/bin`; until then Whisper ran on
DirectML and Kokoro on the CPU. Because CUDA Toolkit 13.2 is on the PATH, the Engine took cudart, cuBLAS and
cuFFT from it instead of downloading them, so `cublas64_13.dll` was loaded from both the install folder and the
toolkit; no error came of it. The log line for Kokoro on the CPU said "Force CPU mode requested by user config"
while the cause was the speech memory budget; the line now names both causes.

#### What this run does not prove

The App, a Windows machine without the CUDA Toolkit, the Vulkan and CUDA 12 packs, big models (the disk had
26 GB free), long soak. Why `cudart64_13.dll` from the install folder was not seen loaded is `?`.

Logs: [`test/cloud/runs/2026-12-01-run88-windows-0.2.0-e2e/`](../cloud/runs/2026-12-01-run88-windows-0.2.0-e2e/).

<a id="run-87"></a>

## Run 87 (2026-12-01)

#### Setup

| Item | Value |
|---|---|
| Machine | Google Cloud `g2-standard-4`: 4 vCPU Intel Xeon @ 2.20 GHz, 15 GB RAM, NVIDIA L4 (23,034 MiB), driver 580.178.04, Ubuntu 24.04 Deep Learning image; a new VM, deleted after the run |
| Release | `v0.2.0`, installed with `install.sh` from `main` (`CLUAIZ_APP=0`, GPU packs chosen by the installer) |
| Server | `CLUAIZ_HOME=~/ch`, port 8011, `LD_LIBRARY_PATH` unset (the image's CUDA toolkit is not used) |
| Scripts | `test/cloud/remote/release_tests.sh` + `checks.py` + `models.txt`, then `flows_check.sh` (in the run folder) |

#### Results

| Check | Result |
|---|---|
| Install | 40 s; core, `llama-cuda13`, `cudart13`, `onnx-cuda13`: 4 / 4 checksum OK |
| Pulls | 7 / 7 exit 0 (Mistral Small 24B: 124 s) |
| Chat, short and long prompt | Qwen3 4B, Gemma 3 12B, Mistral Small 3.2 24B: 6 / 6, all Full GPU at 16,384 context; generation 85.7, 31.6 and 17.4 t/s |
| Speech | Kokoro (ONNX) and Qwen3-TTS (GGUF) answer; Whisper turns the Kokoro audio back into "Rivers carry water to the sea." |
| Embeddings | BGE-M3: pass |
| Mixed rounds | 5 rounds of chat, ONNX TTS, embeddings, STT, GGUF TTS: 25 / 25 |
| Total | 35 / 35 calls pass (`checks.log`: "failed 0 of 35") |
| Automation | `cluaiz flow validate`, `save`, `run` (2 steps, set + ask, succeeded in 5,233 ms) and `logs`: all exit 0 |
| Libraries the server loaded | ggml, llama, cudart, cublas and both ONNX Runtime CUDA providers from `~/.cluaiz/bin`; cuDNN 9 from `~/ch/bin` (downloaded by the Engine) |

The ONNX GPU packs of 0.2.0 come from Microsoft's NuGet packages (`.github/workflows/cluaize-onnx-driver.yml`).
This run is the first on a GPU: Kokoro reports "ONNX on the GPU: it took 0.27 GB there". The Engine downloads
cuDNN 9 and the CUDA runtime on the first ONNX use (log 08:49:12 to 08:51:13); the speech calls in that window
ran on the CPU and passed.

#### What this run does not prove

The App (no display on the VM), Windows and macOS installs of 0.2.0, the Vulkan and CUDA 12 packs, long soak
under load. ONNX Runtime prints "241 Memcpy nodes are added to the graph" for Kokoro on CUDA; its speed effect
was not measured.

Logs: [`test/cloud/runs/2026-12-01-run87-release-0.2.0-e2e/`](../cloud/runs/2026-12-01-run87-release-0.2.0-e2e/).

<a id="run-72"></a>

## Run 72 (2026-11-25)

#### Setup

| Item | Value |
|---|---|
| Machine | GCP g2-standard-8 (the run 48 VM): Intel Xeon 2.20 GHz, 8 vCPU, 31 GiB RAM, NVIDIA L4 23 GB, driver 620.70.06; Debian 13, kernel 6.12.117, glibc 2.41 (`raw/e2e/machine.txt`) |
| Build | `build.sh`: `cargo build -p cmd --release --locked` of `7498b6b4` (llama.cpp submodule `96b0cfb2d`), 1,473 s, rustc 1.100.0, CUDA toolkit 13.2 with `CUDA_ARCHITECTURES=89` (L4 only), then `.github/scripts/package_core.sh` and the CUDA driver + runtime libraries beside it, as the release packs install them. Not a CI artifact (CI builds the default arch set with the 12.8.1 / 13.4.1 containers). Binary SHA-256 `06fbf091...82012916` (`raw/build.log`, `raw/e2e/machine.txt`) |
| Server | `cluaiz serve` from the package folder, fresh isolated `CLUAIZ_HOME` (`~/run72/home`), `CLUAIZ_PORT=8013`, `CLUAIZ_HOST=127.0.0.1`; auth settings left at their defaults (not required, not changed) |
| Models | pulled with `cluaiz pull`: Qwen3.5-0.8B Q4_K_M (chat), embeddinggemma-300M Q8_0, Kokoro-82M UINT8, moonshine-tiny INT8 (`raw/e2e/pulls.txt`) |
| Tools in the home | math plugin, filesystem MCP (`cli_plugin_install`, `cli_mcp_install`) |
| Scripts | `e2e.sh` (CLI `cli_checks.sh`, HTTP `release_e2e.py`, `tools_checks.py`, the CEP and MCP journeys of `test/cep`), `e2e_node.sh` (second pass after Node.js 20 / npm 9 were installed, so the filesystem MCP could start), `soak.sh` (unchanged `test/release_soak/soak.py` + `bg_users.py` + `sampler.sh`), `analyze.py`, `scrub.sh` |
| Rerun | on the VM: `bash build.sh <repo> <out>`; `bash e2e.sh <package> <repo> <out>/e2e`; `bash e2e_node.sh <package> <out>/e2e`; `bash soak.sh <package> <repo> <out>/soak 120 7201`; `python3 analyze.py <out>/soak` |

#### Results: end-to-end checks (`raw/e2e/`)

| Part | Result |
|---|---|
| CLI, 26 commands (`cli_summary.txt`) | 23 exit 0. `flow save` exit 1: non-interactive, the permission prompt read no answer and the flow was not saved (by design); `flow run` and `flow logs` then exit 1 (no such flow). With `y` answered: saved, `flow run` succeeded in 17,524 ms, 2 steps (`cli_flow_save_yes.txt`, `cli_flow_run_after_save.txt`). `run` answered `4`; headless `agent` read notes.txt and answered 4917; `bench` pp64 5,205 t/s, tg16 258 t/s (Full GPU, 1 run) |
| HTTP, 41 checks (`http_summary.txt`) | 40 / 41. The one failure is `chat_vision` text first: red 448x448 image, the model called `read_item` for "image" and did not name the colour; image first answered "solid red". Same bug as run 76 (fixed there in `0961d0ee`, after this build). `long_input_option_b` 3 / 3 real answers with the marker, 10.5-10.6 s (filesystem MCP not running in this pass) |
| HTTP second pass with Node.js (`http_summary_node.txt`) | 4 / 5: `chat_tools`, `vision_tools_call`, `json_schema_with_tools` pass; `long_input_option_b` 3 / 3 with the marker, 127.5-127.7 s (now with the filesystem MCP's tools in the loop); `chat_vision` text first fails as above |
| Tool and permission checks (`tools_summary.txt`, `tools_summary_node.txt`) | first pass 7 / 8 (`A2_files_tool_default_workspace`: listing null, because without `npx` the filesystem MCP could not start); second pass 8 / 8. The `..` listing and `../session.token` read did not leak the token; `workspace.set` to the home is refused; math runs without an approval prompt in sandboxed mode; a waiting flow step shows as running |
| CEP journeys (`journeys_cep.txt`) | 8 / 8 (116 methods in `rpc.discover`; loopback `tasks.list` p50 0.19 ms, p95 0.23 ms) |
| MCP journeys (`journeys_mcp.txt`) | 14 / 14 |

#### Results: soak (`raw/soak/`, `raw/soak/analysis.md` from `analyze.py`)

120 minutes, seed 7201, `soak.py` with 4 users and a server restart every 2 sweeps (10 server starts, 20 sweeps), plus
2 extra users from `bg_users.py` the whole time.

| Scenario | Pass / total | Note |
|---|---|---|
| bad_json, cancel_stream, concurrent, empty, logprobs, multi, n, single, stream, think_on, unknown_model | 210 / 210 | |
| `max_tokens` (`max_tokens` 48 + `max_completion_tokens` 5, pass = `completion_tokens` <= 5) | 0 / 19 | 19 / 19 replies HTTP 200 with `completion_tokens` 192, `finish_reason` length, 196 content chars: `max_completion_tokens` was ignored and the limit applied per tool step, not to the whole loop. Fixed in `95476879`, checked in run 78 |
| `long_input` (marker + 1,500 `word`, `max_tokens` 48, 180 s client timeout) | 0 / 20 | 19 client timeouts at 180 s; 1 reply after 164 s: prompt 6,212 tokens, 48 completion tokens, content was `<tool_call>` text, no marker. In the e2e pass without load the same request answered 3 / 3 (127.5-127.7 s with the filesystem MCP) |
| **total** | **210 / 249** | counts rechecked from `raw/soak/checks.jsonl` on 2026-11-26 |

Extra users (`bg.jsonl`, 207 requests): stream 52 pass, think_off 68 pass, think_on 67 pass; all 20 failures ended in
a server restart window (8 + 8 + 4), none outside one; every pass had the expected answer. 41 requests took more than
60 s (max 371 s); 40 of them overlapped a `long_input` request.

Memory (`sampler.jsonl`, every 10 s, 722 samples): each server process lived 9.6-13.4 minutes; RSS 409-1,378 MiB
(last sample 1,252-1,366 MiB in every process), GPU memory 1,452-1,458 MiB once loaded, threads 12-20, open files
38-134. No process lived long enough to show a slow leak.

#### What this proves

- The release layout built from source on Debian 13 with CUDA runs every feature group on the L4: chat, stream,
  tools, JSON schema, thinking, vision with tools, embeddings, TTS, STT, Ollama routes, CEP, MCP, flows, CLI agent.
- Under two hours of mixed load with restarts, no crash outside planned restarts; failed requests only in restart
  windows, and two known bugs: the `max_tokens` budget (fixed later, run 78) and the text-first vision answer
  (fixed later, run 76).

#### What this does not prove

- Not the CI release artifact (own build, L4 arch only, CUDA 13.2); no CPU-only or Vulkan pack; one model size.
- `long_input` under load: whether it would finish with a longer client timeout, and why the one reply was call
  markup, is not analysed here (runs 70 / 73 cover the loop's final answer without load).
- Memory over hours in one process (restarts every about 12 minutes).

#### Files

`raw/build.log`; `raw/e2e/` (machine, pulls, CLI outputs, HTTP and tools JSONL + summaries, journeys, serve logs and
highlights); `raw/soak/` (soak.py's `checks.jsonl`, `events.jsonl`, `requests.jsonl`, `responses.jsonl`,
`memory.jsonl`, `engine.log.gz` (gzipped, 6.6 MB plain), `bg.jsonl`, `sampler.jsonl`, `analysis.md`, GPU snapshots).
Scrubbed on the VM with `scrub.sh` before copying (user name `<user>`, session token, VM addresses and cloud
project id: 0 files left with any of them); no token in any file.

#### Pending

| Item | Needs |
|---|---|
| `long_input` under load with a longer client timeout | a soak rerun with the fixed build |
| Soak with the run 76 / 78 fixes | a new Linux soak (VM time) |
| CI release artifact on Linux | `install.sh` of the next pre-release on the VM |

Logs, raw results and scripts: [`test/cloud/runs/2026-11-25-run72-linux-release-soak/`](../cloud/runs/2026-11-25-run72-linux-release-soak/)

<a id="run-53"></a>

## Run 53 (2026-11-23)

This is a functional follow-up to Run 52, not a complete 0.2.0 release sign-off. Windows 11 laptop, Ryzen 7 7435HS, 23.69 GiB RAM, RTX 3050 4 GB. The main binary was the existing debug `target/debug/deps/cluaiz.exe`, SHA-256 `F99619FAFFD09744A4427F2B3F2285780D8ED991F6C9C79B8B53C344BB26C40C`. The checkout before tests was `d8df40c6`; the exact source commit of that prebuilt executable is unknown. CLI `--version` and MCP returned `0.1.0 (pre-release)`, not 0.2.0. A second existing debug binary, SHA-256 `66B497B36D2780957FEDC8ECB92418C0BD7A304DD8D0AB79ED6C4CDF2D4868D9`, was used only for the Ollama control.

The Engine used port 8013 or 8014 and isolated `output/release-soak-home`; neither the owner's port 8000 server nor `~/.cluaiz` was used. Four test models were registered inside that home: Qwen3.5 0.8B Q4_K_M with projector, EmbeddingGemma 300M Q8_0, Kokoro 82M UINT8, and Moonshine Tiny INT8. The three non-chat packages and projector were copied from the existing run 49 fixture; no provider keys were used. The `math` plugin and `filesystem` MCP were installed into this test home by the CLI during this run. The binary was not rebuilt and Engine code was not changed.

#### Results

| Area | Valid result | Evidence and limit |
|---|---:|---|
| OpenAI-compatible, Ollama and CEP API matrix | 29/30 | `raw/api_checks.jsonl`; Ollama generate failed answer correctness |
| Ollama generate controls | 0/3 | Same wrong answer with clean Engine CWD, fresh config home, and second debug binary; `raw/api_checks_*` |
| CLI initial matrix | 12/14 | `raw/cli_checks.jsonl`; `config` was a bad harness assertion and `storage` needed a running server |
| CLI corrected storage and config | 2/2 | `raw/cli_checks_retry.jsonl`, isolated server running |
| CLI flow validate/save/list/run/ingest | 5/5 | Same retry file; the flow run succeeded in 6,528 ms with two steps, and ingest generated two real vectors |
| CLI flow logs | 1/1 corrected retry | Earlier assertion expected the flow name, but the CLI prints run id and status; another retry without a server failed. Server-backed retry passed. All attempts remain in `raw/cli_checks_retry.jsonl`. |
| Headless agent | 1/1 | Read the test workspace's `notes.txt` and returned 4917; retry file |
| Installed math, filesystem, flow-step checks | 8/8 | `raw/tools_checks_installed_tools.jsonl`; includes a refusal to set the Engine home as workspace and a running step with an id |
| CEP journey | 8/8 | `raw/cep_journeys_isolated.txt`; 116 discovered methods, batch, tasks and audit checks |
| MCP over HTTP and stdio | 14/14 | `raw/mcp_journey_isolated.txt`; invalid write and invalid arguments were refused |
| Five 448x448 images | 5/5 | `raw/vision/run53_five_images.txt`; all answers Red, text-first and image-first alternating, GPU free 885-889 MiB after requests |
| One red video | 0/1 | HTTP 400, native video decoder unavailable because the media/OCR pack is absent; `raw/video_check.jsonl` and `raw/responses.jsonl` |

The API matrix covered chat, streaming usage, stop, max tokens, `n`/logprobs refusal, logit bias, function calls, per-chat approval mode validation, two image part orders, multi-turn cache, embeddings, TTS, STT, ingest, Ollama version/tags/show/chat/embed/ps, 18 CEP reads, live port, events and config round trip. Each API check's request, reply, duration and result is in `raw/api_checks.jsonl`; the reused Run 49 driver trims long request and reply bodies at 1,500 characters, so this is not a complete wire transcript. The initial matrix's one failure was `/api/generate`: the capital-of-France prompt returned a Cluaiz description. See [`bugs/ollama-generate-unrelated-answer.md`](../cloud/runs/2026-11-23-run53-api-matrix/bugs/ollama-generate-unrelated-answer.md.txt).

The video request used the documented `video_url` shape and a generated 2,246-byte red MP4. Its failure is recorded in [`bugs/video-decoder-unavailable.md`](../cloud/runs/2026-11-23-run53-api-matrix/bugs/video-decoder-unavailable.md.txt). This setup lacked the native media pack; the result does not establish behavior of a packaged release with that pack.

#### Test-harness incident and exclusions

The first CEP journey command used PowerShell's read-only `$HOME` variable by mistake. Its printed 8/8 is **excluded** and saved as `raw/cep_journeys_invalid_home.txt`. It created test files in the Windows profile root. Their creation times were verified and those newly created files and folders were removed. A pre-existing `cluaiz_Core.log` in that profile had test lines appended and was preserved. The correct command used `$testHome`; its isolated 8/8 result is the one counted above.

Before considering a long soak, this shared laptop had 3.75 GiB free RAM and 2256 MiB free VRAM. A two-hour leak or speed claim would be confounded by the other workload, so this run did not start it. Provider checks were not run; no provider keys were loaded. OCR was not tested because the docs say the OCR pack is absent from release packages. Small-then-large image, audio input to chat, model switch during chat, restart mid-chat, all 30 requested workflows, approval mode full-access tightening, CLI pull/rm/ps, and release/Linux/macOS builds remain untested in this run. Run 49-52 contain earlier evidence for some paths, but their results are not counted here.

All saved Run 53 files were scanned for the isolated session token, username, IPv4 loopback address and common provider-key prefixes before commit. No test result in this folder contains a provider key. Reproduction scripts are `suite.py`, `cli_matrix.py`, and `video_probe.py`; they require an isolated home and ports other than 8000 and 8011. The original Run 49 and Run 50 drivers are linked from those scripts and remain unchanged.

Logs, raw results and scripts: [`test/cloud/runs/2026-11-23-run53-api-matrix/`](../cloud/runs/2026-11-23-run53-api-matrix/)

<a id="run-19"></a>

## Run 19 (2026-11-16)

| | |
|---|---|
| Machine | 1 vCPU (AMD EPYC 9354P, AVX-512), 3.8 GB RAM, no swap, no GPU, Ubuntu 24.04; a website container runs beside it (about 0.6 GB of the machine's memory in use before Cluaiz starts) |
| Cluaiz | v0.1.0 re-published release (tag `eb11d47d`); server on 127.0.0.1:8011 in a 2.9 GB memory scope |
| Scripts | [`vps19/`](../cloud/remote/vps19/): `run19.sh` (phases), `sampler.py` (one row per second), `workloads.py`, `analyze.py` |
| Records | [`results-run19/`](../cloud/runs/2026-11-16-run19-vps-deep/results-run19/): `resources.csv` (1,556 seconds), `phases.md`, `results.jsonl`, `steps.log`, every log |

The first attempt ([`results-run19-attempt1/`](../cloud/runs/2026-11-16-run19-vps-deep/results-run19-attempt1/)) is not used: run 18's server was still
running, so the planner saw too little free RAM and most phases failed. The scripts now stop the server by the
PID that listens on its port.

#### Memory and CPU per phase

From [`phases.md`](../cloud/runs/2026-11-16-run19-vps-deep/results-run19/phases.md.txt). "Anon" is memory the Cluaiz processes really hold; "mapped" is the
model file mapped into memory, which the kernel can drop and read again. Machine memory includes the website
and the page cache that counts as used.

| Phase | Machine memory peak | Cluaiz anon peak | Cluaiz mapped peak | Cluaiz CPU avg |
|---|---|---|---|---|
| Before Cluaiz | 619 MB | 0 | 0 | 0% |
| Server idle, no model | 634 MB | 9 MB | 35 MB | 0% |
| Qwen3 0.6B chat | 1.33 GB | 741 MB | 414 MB | 92% |
| Llama 3.2 1B chat | 1.24 GB | 661 MB | 813 MB | 93% |
| Qwen3 1.7B chat | 1.58 GB | 971 MB | 1.10 GB | 92% |
| Llama 3.2 3B chat | 2.23 GB | 1.63 GB | 1.97 GB | 91% |
| Qwen3 4B chat | 2.59 GB | 1.93 GB | 2.42 GB | 90% |
| Speech (TTS + 3 STT models) | 2.34 GB | 1.71 GB | 1.21 GB | 97% |
| 3 minutes of everything at once | 2.60 GB | 2.00 GB | 1.10 GB | 98% |

One request uses the whole vCPU. The website answered every check during the whole run.

#### Chat models on the CPU (1 thread)

`cluaiz bench`, prompt 512, generation 128, 2 runs; chat through the server, 3 requests of up to 64 tokens.

| Model (Q4_K_M unless named) | File | Planner RAM | Prompt t/s | Generation t/s | First token, cold / warm |
|---|---|---|---|---|---|
| Qwen3 0.6B | 379 MB | 1.09 GB | 116.0 | 36.3 | 1.9 / 0.2 s |
| Llama 3.2 1B | 771 MB | 1.11 GB | 61.6 | 21.5 | 3.5 / 0.4 s |
| Gemma 3 1B | 769 MB | 1.35 GB | 60.7 | 14.5 | 2.5 / 0.4 s |
| Qwen3 1.7B | 1.1 GB | 1.55 GB | 32.9 | 14.5 | 3.6 / 0.5 s |
| Llama 3.2 3B | 1.9 GB | 2.35 GB | 18.8 | 8.8 | 9.9 / 1.1 s |
| Phi-4-mini | 2.4 GB | 2.35 GB | 17.1 | 6.4 | 10.3 / 1.0 s |
| Qwen3 4B | 2.4 GB | 2.91 GB | 12.9 | 6.2 | 13.8 / 1.3 s |
| Bonsai 4B Q1_0 | 546 MB | 1.12 GB | 6.4 | 5.8 | 4.4 / 2.3 s |
| Ternary-Bonsai-2-4B Q2_0 | 1.8 GB (with mmproj) | 1.77 GB | 5.6 | 4.3 | 6.2 / 4.0 s |
| Qwen3 8B | 4.7 GB | 5.27 GB | refused: "3.66 GB short", with the reason | - | - |

#### Speech (ONNX) and embeddings

Real-time factor = processing time / audio length; below 1 is faster than real time. Word recall = share of the
spoken words found in the transcript.

| Model | 3.6 s audio | 6.6 s audio | 10.6 s audio | Word recall |
|---|---|---|---|---|
| Kokoro-82M uint8 (TTS) | 1.16 (first call) | 0.53 | 0.55 | - |
| moonshine-tiny int8 (STT) | 0.29 | 0.14 | 0.09 | 1.00 / 0.93 / 0.76 |
| moonshine-base int8 (STT) | 0.32 | 0.21 | 0.16 | 1.00 / 0.93 / 0.97 |
| whisper-base int8 (STT) | 0.65 | 0.33 | 0.24 | 1.00 / 0.79 / 1.00 |

Embeddings, embeddinggemma-300M Q8_0: 200 sentences in 12.4 s (16.1 per second), 768 dimensions.
`cluaiz ingest`: 141 bytes in 33 ms, 35 KB in 31 ms (text and chunks; no vectors without a vector model set).

#### Load

Requests at once, short answers (up to 48 tokens):

| Model | 1 | 2 | 4 | 8 |
|---|---|---|---|---|
| Qwen3 0.6B, total t/s | 4.5 (included a model switch) | 27.5 | 27.2 | 27.7 |
| Qwen3 0.6B, slowest request | 3.8 s | 1.4 s | 3.5 s | 5.9 s |
| Llama 3.2 3B, total t/s | 3.3 (included a model load) | 7.0 | 5.8 | - |
| Llama 3.2 3B, slowest request | 14.4 s | 9.2 s | 18.0 s | - |

Requests wait their turn; none failed. The total speed does not grow past 2 at once on 1 vCPU.

Everything at once for 3 minutes (2 chat streams on Qwen3 0.6B, embeddings, Kokoro TTS, moonshine-tiny STT, a
Groq chat): 71 chat answers (average 5.0 s), 212 embedding calls (0.8 s), 16 TTS (11.3 s), 16 STT (11.3 s), no
local failure. All 97 Groq requests failed with Groq's free-tier limit (429 "Rate limit reached ... requests per
minute"); the server logged the reason for each.

#### Cloud provider, automation and the coding agent

| Test | Result |
|---|---|
| `cluaiz provider add groq --key-env GROQ_API_KEY`, `provider models` | works; the key stays in the environment |
| Coding agent with `groq/openai/gpt-oss-20b`: write `calc.py` and `test_calc.py`, run the tests | done in 4 s; our own `python3 -m unittest` run: OK. Cluaiz used no CPU worth noting while the provider answered |
| Coding agent with local Llama 3.2 3B | did not start: "Does not fit ... 0.89 GB short" (see problem 1) |
| Flow `vps-notes`: local model step, Groq step with a JSON schema, file write | `validate` and `save` work; `flow run` ended with "tasks.result ... error sending request" after 10 s and the file was not written (see problem 2) |
| Qwen3 8B (5.27 GB needed, 3.8 GB machine) | refused before loading, with the missing amount |

#### Problems found

1. **The CLI misses a busy server.** `agent` (and `run`) check for a running server with an 800 ms request
   ([`chat/remote.rs:25`](../../cmd/src/chat/remote.rs)). With the one vCPU busy, the check timed out, so
   the agent tried to load the model in its own process next to the server and the planner refused for memory.
2. **`cluaiz flow run` gives up on a busy server.** Each `tasks.result` request waits 5 s on the server and times
   out after 10 s on the client ([`cli/flow.rs:12`](https://github.com/cluaiz/cluaiz/blob/877b0ea00eb4ab0d7d639bac70dfbb0bc91f5b43/cmd/src/cli/flow.rs#L12)); here the model load took
   8 s and the CPU was full, the request failed and the command exited 1. The run's final state and why the file
   was not written are not known yet.
3. From run 18: Llama 3.2 3B left `<|python_tag|>` in the answer after a tool result; the coding agent reported
   success when a 3B model changed nothing.
4. From run 16: Ternary-Bonsai Q2_0 is 13-20% slower than official llama.cpp b12428 on this CPU.
5. Not Cluaiz: Groq's free tier allows a few requests per minute, so the provider part of the load test failed.
6. On a server reachable from a network, API authentication should be on (`cluaiz token create`); Cluaiz prints
   this note when a provider is added and authentication is off.

#### Sizing (from these measurements)

Everything ran on this one machine (1 vCPU, 3.8 GB); smaller machines were not tested. The memory column is what
Cluaiz held at the peak of that phase, plus about 0.6 GB for the operating system.

| Use | Cluaiz memory at the peak | Machine this points to |
|---|---|---|
| API server with cloud providers, flows, agent with a provider model | under 0.1 GB | 1 vCPU, 1 GB |
| Speech (Kokoro TTS, moonshine or whisper-base STT) and embeddings | 1.7 GB anon + mapped files | 1 vCPU, 2-4 GB |
| Chat models up to 1.7B (14-36 t/s generation) | up to 1.0 GB anon | 1 vCPU, 2 GB |
| Chat models of 3-4B (6-9 t/s) with speech | 2.0 GB anon | 1 vCPU, 4 GB |
| 7-8B chat models | needs 5.3 GB by the plan | 8 GB or more |

More vCPUs were not tested here; on 1 vCPU, parallel requests share the same speed.

Logs, raw results and scripts: [`test/cloud/runs/2026-11-16-run19-vps-deep/`](../cloud/runs/2026-11-16-run19-vps-deep/)

<a id="run-6"></a>

## Run 6 (2026-11-09)

> **Summary.** Release v0.1.0 (first build, commit `e3beb91c`) installed by its one command on clean cloud
> machines: AWS Graviton2 (Linux ARM64, the first run of that core on hardware), an AWS Sapphire Rapids Xeon
> (Ubuntu 24.04 and Windows Server 2025), Docker images of Ubuntu 22.04 / 24.04, Debian 12 / 13, Rocky 9 and
> Fedora 42, and a GitHub macOS 15 runner (Apple M1, virtual). Every supported system installed, answered with
> Qwen3 0.6B and benchmarked; older Linux stopped with the glibc message. The runs found the bugs fixed in
> `f2769a6c`, `18edfb0c`, `2c9c76b9`, `c30bb908`, `772d790d` and `b3293e20`; v0.1.0 was then rebuilt from
> `bbaae441` with those fixes.

No GPU in this run: these machines have none (or, on macOS, a virtual one), so it covers install, the CPU
build, the planner and the server. Model: `unsloth/Qwen3-0.6B-GGUF` Q4_K_M, `cluaiz bench -r 2` (pp512, tg128).

#### Machines and results

| Machine | OS | Install | Model answers | pp512 t/s | tg128 t/s | CPU build ggml loaded |
|---|---|---|---|---:|---:|---|
| AWS t4g.small: Graviton2 (Neoverse-N1), 2 vCPU, 1.8 GB | Ubuntu 24.04 ARM64 | ✅ `install.sh` | ✅ | 56.6 | 23.9 | `armv8.2_2` |
| AWS c7i-flex.large: Xeon Platinum 8488C (AVX-512, AMX), 1 core / 2 threads, 3.7 GB | Ubuntu 24.04 x64 | ✅ `install.sh` | ✅ | 192.3 | 19.3 | `sapphirerapids` |
| AWS m7i-flex.large: same Xeon, 7.7 GB | Windows Server 2025 | ✅ `install.ps1` | ✅ | 130.9 | 18.5 | `cascadelake` (no sapphirerapids build on Windows) |
| GitHub `macos-15`: Apple M1 (virtual), 7 GB | macOS 15.8 | ✅ `install.sh` | ✅ | 176.7 | 2.1 | Metal (`MTL0`, virtual GPU) |
| Docker on the x64 machine | Debian 13, Fedora 42, Ubuntu 24.04 | ✅ | ✅ | | | |
| Docker on the x64 machine | Ubuntu 22.04 (glibc 2.35), Debian 12 (2.36), Rocky 9 (2.34) | ⛔ stops: "Cluaiz needs glibc 2.38 or newer" (the installer text on 2026-11-09; 2.39 since 9df63744) | | | | |

Also on the 3.7 GB x64 machine: Qwen3 4B Q4_K_M (2.3 GB file) planned CPU only, 4096 tokens, 2.91 GB, answered;
pp512 23.1 t/s, tg128 3.3 t/s.

The macOS runner's GPU is virtual: the run shows that auto placement uses Metal (`Full GPU`, all layers), not
how fast a real Mac is. Speeds on a real Mac: [M5 run](#mac-m5).

#### Checks

| Check | Result |
|---|---|
| PATH after install | bash: `~/.bashrc`; zsh with no `~/.zshrc` (a new macOS account): the file is created; fish: `conf.d/cluaiz.fish`. A new shell finds `cluaiz` in each (Ubuntu and macOS) |
| Windows PATH | the user PATH gets `~\.cluaiz\bin` |
| `cluaiz status` | names the GPU backend that loaded (`none, models run on the CPU`, or `MTL0: ...`) |
| Port already in use | `port 8011 is already in use by another program ... cluaiz permission port <number>`, exit 1 |
| `cluaiz serve` + `/health` | 200; stops on Ctrl+C |

#### Bugs found, and their fixes

| Bug | Fix |
|---|---|
| The README Quick Start `cluaiz run <repository> "prompt"` printed "already downloaded" and did not answer; a first `run` downloaded and stopped | `f2769a6c` |
| GitHub answered HTTP 500 for a release file for a few minutes after publishing, and the install failed | `18edfb0c` (curl retries 3 times) |
| `api.github.com` answered 403 (60 calls an hour per IP) on GitHub's macOS runners; the same happens on shared office, CI and mobile IPs | `2c9c76b9` (fall back to the releases feed) |
| The pull summary showed Qwen3-0.6B as "6B" | `c30bb908` |
| `status` named Windows Server 2025 "Windows 11" | `772d790d` |
| `cluaiz mcp start` and `cluaiz plugin link` only printed a message | `b3293e20` (removed) |
| The installer printed color codes into logs | `18edfb0c` |
| `cluaiz.com/install.sh` answered 403 (a Cloudflare challenge) to cloud IPs | the site's bot setting was changed; 200 from AWS since |

#### Not covered

GPU packs (CUDA 12 / 13 on Windows and Linux other than the RTX 3050 and the T4 above, Vulkan), integrated
GPUs, two GPUs, and speed on a real Mac.

Logs, raw results and scripts: [`test/cloud/runs/2026-11-09-run6-cpu-os-matrix/`](https://github.com/cluaiz/cluaiz/blob/877b0ea00eb4ab0d7d639bac70dfbb0bc91f5b43/test/cloud/runs/2026-11-09-run6-cpu-os-matrix/RESULTS.md)

<a id="mac-m5"></a>

## Mac: MacBook Air M5 16 GB (2026-10-28)

> **Summary.** The macOS release installed with its one command in about 2 minutes and served chat. At the same
> settings it matched plain llama.cpp (`llama-bench` built with Metal from the same llama.cpp commit): Qwen3-4B
> prompt 104–111 vs 105–110 t/s, generation 22.7–24.6 vs 22.1–22.5 t/s. But on this Mac the engine never used
> the Metal GPU: the hardware probe finds only NVIDIA GPUs, it read free RAM as 0.00–0.75 GB of 16 GB, and a
> request's `n_gpu_layers -1` was changed to 0. Auto placement refused even the 2.3 GB model (HTTP 500), and
> Gemma 3 12B was skipped. The numbers above are therefore the CPU with llama.cpp's op offload, not Metal.

#### Machine
| | |
|---|---|
| Mac | MacBook Air (Mac17,3), Apple M5: 4 performance + 6 efficiency cores, 8-core GPU, Metal 4 |
| RAM | 16 GB unified |
| OS | macOS 26.6.2 (25G83) |
| Power | charger connected |
| SSD | 2 GB written at 5.1 GB/s |
| Install | `install.sh` from `main`, release v0.1.0 core `mac-arm64` (77.6 MB, checksum OK), `CLUAIZ_HOME=~/cluaiz-mactest/home`, port 8011 |
| Script | [`test/mac/mac_test.sh`](../mac/mac_test.sh), 41 minutes (35 of them model downloads) |

The tester's user name, host name and the Mac's serial number and IDs were removed from these logs.

#### Results (Qwen3-4B Q4_K_M, tokens per second)

| Mode | Result | What the engine ran | Engine prompt / gen | llama-bench prompt / gen (same settings) |
|---|---|---|---|---|
| auto | **FAIL** (HTTP 500) | refused: "needs 2.91 GB more RAM than allowed" | - | - |
| gpu (`n_gpu_layers -1`) | PASS | `n_gpu_layers 0` | 104 / 22.7 | 110 / 22.1 |
| split | PASS | `n_gpu_layers 0` | 111 / 24.6 | 105 / 22.5 |
| cpu (`n_gpu_layers 0`) | PASS | `n_gpu_layers 0` | 88 / 17.2 | 82 / 16.3 |

Gemma 3 12B Q4_K_M (6.8 GB): skipped by `run.py`, because the engine reported less free RAM + VRAM than the file.
No run had every layer on the Metal GPU, so how far these numbers are from Metal speed is not known from this run;
`mac_test.sh` now also runs `llama-bench -ngl 99` on each model for that reference.

#### Engine problems found
| # | Problem | Evidence | Status |
|---|---|---|---|
| 1 | The hardware probe asks NVML only, so an Apple GPU (and an AMD or Intel GPU on Vulkan) is not seen: `GPU: none`, auto placement never offloads. llama.cpp itself loaded the Metal backend (`Backends loaded; GPU offload available`). | `planner.log`, `server.log` line 8 | fixed on `main`: GPUs of llama.cpp's own backends when NVML finds none; on unified memory the GPU part is counted in RAM too |
| 2 | Free RAM read as 0.00 GB (once 0.75) of 16 GB. sysinfo 0.30 on macOS counts free + inactive + purgeable pages minus the compressor's pages, which reaches zero when macOS compresses memory, so the planner refused a 2.9 GB plan. | `planner.log` `RAM: free 0.00 of 16.00 GB` | fixed on `main`: free RAM computed as Activity Monitor does |
| 3 | A request's `n_gpu_layers -1` became 0 when no GPU was detected, against the rule that a user setting goes to llama.cpp as it is. | `planner.log` `User setting: ... n_gpu_layers 0` | fixed on `main` (planner) |
| 4 | A refused load answers HTTP 500 (server error) instead of a client error with the reason. | `run_qwen3-4b-gguf.log` | fixed on `main`: HTTP 503 with `code: insufficient_memory` |
| 5 | Install output: `curl: (56) Failure writing output` while finding the release, and a "Ghost Execution Detected" warning for the binary the installer just placed. Neither stopped the install. | `install.log` | fixed on `main` |

The fixes are checked by unit tests and a macOS build check of the hardware crate; they have not run on a
Mac yet. That needs a release with them (`CLUAIZ_VERSION`) and `mac_test.sh` again.

#### Files
`mac_test.log` (the console), `machine.txt`, `install.log`, `installed_files.txt`, `pulls.log` and `pull_*.log`,
`llama_bench_build.log`, `server.log`, `planner.log` (every plan the server printed), `run_*.log` and
`RESULTS_*.md` (from `test/engine_regression/run.py`), `loaded_libs.txt` (empty: the server had already unloaded).

Logs, raw results and scripts: [`test/mac/runs/2026-10-28-m5-air-16gb/`](../mac/runs/2026-10-28-m5-air-16gb/)

## All logs

| Run | Folder |
|---|---|
| 114 | [`2026-12-07-run114-release-cpu`](../cloud/runs/2026-12-07-run114-release-cpu/) |
| 72 | [`2026-11-25-run72-linux-release-soak`](../cloud/runs/2026-11-25-run72-linux-release-soak/) |
| 53 | [`2026-11-23-run53-api-matrix`](../cloud/runs/2026-11-23-run53-api-matrix/) |
| 19 | [`2026-11-16-run19-vps-deep`](../cloud/runs/2026-11-16-run19-vps-deep/) |
| Mac M5 | [`2026-10-28-m5-air-16gb`](../mac/runs/2026-10-28-m5-air-16gb/) |
| 6 | [`2026-11-09-run6-cpu-os-matrix`](https://github.com/cluaiz/cluaiz/blob/877b0ea00eb4ab0d7d639bac70dfbb0bc91f5b43/test/cloud/runs/2026-11-09-run6-cpu-os-matrix/RESULTS.md) |

<a id="run-138"></a>

## Run 138 (2026-12-14): Windows working tree

Five final Cargo suites reported 619 passed, 0 failed and 31 ignored. The tree included pending chat, provider and runtime edits while storage changes were being committed through 8ebe2623. Exact clean checkout for the entire run: ?. The command build succeeded. The local debug executable hashed at archival time was 86B9C6EF610AAB9CF471778F42F8B938A4F4AD4A1BF7B3B6D7E78ACAE1831708. No inference speed was measured.

| cargo test -p | Passed | Failed | Ignored | Log in [138](../cloud/runs/2026-12-14-run138-windows-storage/) |
|---|---:|---:|---:|---|
| cluaiz-agents | 305 | 0 | 6 | agents-host.log |
| cluaiz-api | 172 | 0 | 15 | cluaiz-api-host.log |
| cluaiz-automation-host | 3 | 0 | 0 | cluaiz-automation-host-host.log |
| cluaiz-core | 77 | 0 | 0 | cluaiz-core.log |
| onnx-engine | 62 | 0 | 10 | onnx-engine-host.log |

Use a separate CLUAIZ_HOME per suite, CLUAIZ_PORT=8011, CARGO_BUILD_JOBS=1 and RUST_TEST_THREADS=2. Run each package separately and build with cargo build -p cmd. Exclude filtered retries. Earlier sandbox attempts failed on the ONNX download and a child process query. See status.log, timeout.log and the host logs. The earlier full agents failure log was not preserved.

### Cloud checks to carry forward

Run [134](../cloud/runs/2026-12-12-run134-engine-cloud/) test_summary.txt reports exit 0 for agents, API, runtime and automation host. Run [135](../cloud/runs/2026-12-13-run135-db-granite-journeys/) reports four agents failures. Its filtered database retry passed 107 tests with one ignored. Its terminal timeout retry failed, as did both real sandbox tests. Recheck these on Linux with the required isolation available. Run [136](../cloud/runs/2026-12-13-run136-gaps-and-gpu/) built on L4 but model lookup blocked Granite and MTP. See [tool coverage](tools-and-agents.md#cloud-tool-coverage).

### Run 138 coverage for the next candidate

The 31 ignored tests below did not run in these five package totals. The line numbers refer to [Run 138 logs](../cloud/runs/2026-12-14-run138-windows-storage/). Match tests by name when comparing a later run.

| Package and log | Count | What to supply or check |
|---|---:|---|
| Agents, agents-host.log lines 51, 78 and 191 | 3 | Command concurrency, growing turn history and a million events. Allow enough time for scale tests. |
| Agents, lines 327 and 334-335 | 3 | Real MCP server, Git and an active OS sandbox. Run 135 failed both sandbox tests because no backend was available. Check the backend before repeating. |
| API, cluaiz-api-host.log line 131 | 1 | Explicit temporary home for session token persistence. Keep the token out of output. |
| API, lines 276-279, 356, 364-365, 380, 387-388, 445 and 452 | 12 | Final executable and selected real models for planning, attachments, embeddings, ingestion, audio, speech and video. |
| API, lines 405 and 436 | 2 | A model with multi-token prediction for stream usage and a reasoning model for interruption and follow-up. |
| ONNX, onnx-engine-host.log lines 39-42, 52, 68, 76 and 108 | 8 | Speech fixtures, pronunciation, token counts, diagnostic readings and real synthesis. |
| ONNX, lines 85 and 107 | 2 | CUDA provider provisioning and a real image graph with its processor. |

The [Run 134 context check](../cloud/runs/2026-12-12-run134-engine-cloud/results/named_context.log) covered two finished jobs. To test overlapping streams, send concurrent requests of different lengths and check each final context against its own output. Include cancellation and a follow-up. Run 138 checked the remaining explicit provider limit in a request body. Live provider usage with and without reported counts is a separate check.

Run 135 passed the SQL conformance, two-writer and embedding tests in [the filtered rerun](../cloud/runs/2026-12-13-run135-db-granite-journeys/results/test_memory_dbs.log). The [terminal retry](../cloud/runs/2026-12-13-run135-db-granite-journeys/results/test_terminal_timeout.log) still failed. Retain both outcomes until a full Linux run checks them together.

<a id="run-137-vm"></a>

## Run 137 (2026-12-14): VM regression at 8ebe2623

[Run 137 evidence](../cloud/runs/2026-12-14-run137-beta-parity-regression/) is tracked at 1e953600. Reuse the scripts in that directory with separate homes and port 8011. Do not include credentials in an archive.

| Executable | SHA-256 |
|---|---|
| CPU | 62b72249c086ae328376996d70878ed27ad2918f940a5c1d754eb5903a77a292 |
| L4 | e8806c1a237d5c7eaf4b1a7ee193b60f2103402946f4af66cabe4d0516727443 |

In results/test_summary.txt core, API, automation host, CEP docs and ONNX returned zero. The agents library reported 293 passed, one failed and three ignored. The timeout check saw a surviving child in state S. The second agents invocation reproduced it. Both real confinement tests stopped because no backend was available. The VM reported bubblewrap 0.9.0. Check the namespace probe under the test user before rerunning.

On L4, results_l4/test_cluaiz_runtime.log reports 25 passed and zero failed. The separate ignored ONNX library run reported two passed and seven failed in test_onnx_ignored.log. Six speech fixtures lacked environment inputs. The CUDA test could not load libonnxruntime_providers_shared.so beside its nested test executable. Model inference on L4 is separate from that CUDA provider check.

Related checks: [storage](memory-and-storage.md#run-137-2026-12-14-four-database-round-trips), [automation](workflows.md#run-137-automation-replay) and [tool calls](tools-and-agents.md#run-137-2026-12-14-l4-controls).

## Run 139 (2026-12-14): targeted CPU and L4 recheck

[Run 139](../cloud/runs/2026-12-14-run139-recheck-three-fixes/) used 8ebe2623 and the three changes now in 80bbc114, fa222678 and e5c019fa. Both patch_verify.txt files identify patch SHA-256 68724db34f75cbf47c7143b79b288774064e400de0fd1b4735f02f4cbfcd4cbf and llama.cpp 066fed9d. These were isolated port 8011 tests. They did not exercise the generated fallback clone or the separate pending runtime edits.

| Machine | Binary SHA-256 | Evidence |
|---|---|---|
| CPU VM | 84c8a59a73a56e1cd39682041861dc432c30a8c33949026bdcb7f8bfad1e0f12 | results/exit_codes.txt and test_agents_full_with_dbs.log |
| NVIDIA L4 | 0f162c9decb83d3ff3735979be3507d261b98d56b674fae89c23d6732d1c0692 | results_l4/exit_codes.txt and test_onnx_cuda_ep.log |

The first agents library test reported two failures in SQL concurrency and live embeddings. With databases configured, 295 library and 11 integration tests passed with six ignored across suites. The Linux argument and child timeout checks each passed. The automation host passed three tests.

The nested CUDA layout test passed on both machines. The strict ONNX CUDA forward pass on L4 passed in 112.37 seconds. Speech fixtures were absent. The two OS sandbox checks failed. See results/bwrap_probe.txt and results_l4/speech_fixtures_check.txt.

The scripts directory contains cpu_run139.sh, cpu_agents_full_dbs.sh and l4_run139.sh. Supply isolated test stores, the recorded model files and a fresh home per case. Review the target paths and replace sanitized placeholders before rerunning. Preserve the individual suite exit codes.

## Run 140 CPU build and context reports

On 2026-12-14, [Run 140](../cloud/runs/2026-12-14-run140-automation-owner/) ran on Ubuntu 24.04.5 LTS, eight virtual Intel Xeon CPUs at 2.20 GHz, 31 GiB visible RAM, no GPU, Rust 1.100.1 and six build jobs. The source was 3c328840 plus the automation diff committed as c54f6205. Windows archive line endings initially prevented git apply. The script normalizes the three affected files. scripts/export.sh reconstructs the archive and patch. scripts/run.sh checks both hashes and uses an isolated home and port 8011.

The checkout lacked the llama.cpp submodule. The fallback fetched 066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5. The default cargo build -p cmd stopped because the CUDA Toolkit was absent. See results/build.log and results/pins.txt. With scripts/cpu.sh, cargo test -p cluaiz-runtime --no-default-features passed 26 tests, including test_context_reports_stay_with_their_request_after_both_jobs_end. The seven offline Python probe tests also passed. These checks do not establish live inference overlap. See results/runtime.log and results/pipeline.log. The three speech fixture variables were unset. See results/speech.txt.

For a repeat, create ~/r140/out before running either script. The archived scripts preserve the commands from the VM. On a CUDA host, compare the checkout hash with the output of `tr -d '\r\n' < engine/llama/llama-revision.txt` in the extracted source directory. The original run.sh comparison can retain a carriage return from the Windows archive. The CPU build stopped before that comparison. The three checkout hashes in results/pins.txt were collected separately.

## Run 141 (2026-12-15): beta verification at ded35623

[Run 141](../cloud/runs/2026-12-15-run141-ded35623-verification/SUMMARY.md) built ded35623 on Ubuntu 24.04.5 without CUDA and on Debian 13 with an NVIDIA L4 and CUDA; both builds exited 0. cluaiz-agents passed 306 tests with 0 failures on each machine, the automation host 4, cluaiz-runtime 26 and the context overlap unit tests 7. Live overlap with three request pairs kept each context report with its own request on CPU (Qwen3 1.7B) and on the L4 (Phi-4 mini); both servers ran one sequence, so the pairs were decoded one after the other. The SQLite copy and switch round trip left nothing uncopied. The ONNX CUDA provider check passed with cuDNN 9.13.0.50.

Against 0.2.0 on Qwen3-30B-A3B Q4_K_M with about 8 GB of free VRAM and a 12 GiB memory limit, three rounds each: bench pp512 was equal (21.46 t/s), tg128 3.5% lower and tg400 1.1% higher. In serving, the first token came 2.8% sooner for a 792-token prompt and 6.1% sooner for a 523-token prompt, while the 128-token answer ran at 17.7 t/s against 19.6 t/s (-9.7%, within 0.5% across rounds). The new server log shows a different llama.cpp graph (max_nodes 5,400 and 6,168 against 4,632); the cause of the slower answer is open. Speech was not run because only short catalogue names were tried. See results.json and results_gpu/ab/.

## Run 142 (2026-12-15): where the slower answer comes from, at 61929a2b

[Run 142](../cloud/runs/2026-12-15-run142-speech-and-decode/SUMMARY.md) repeated the Run 141 serving test on the L4 (Qwen3-30B-A3B Q4_K_M, about 8 GB free VRAM, 12 GiB memory limit, 792-token prompt, 128-token answer, three rounds each) for four builds. Engine 0.2.0 answered at 19.08 t/s and Engine 61929a2b at 17.79 t/s (-6.8%). A plain llama-server built from the llama.cpp revision of 0.2.0 (a2d0fbed) answered at 15.41 t/s and one built from the current revision (066fed9d) at 13.67 t/s (-11.3%), with the same change in answer length (668 to 634 characters). The slower answer comes from the llama.cpp update, not from Engine code. cluaiz-agents passed 307 tests with 0 failures and the OS sandbox tests 2 of 2. Kokoro speech over `POST /v1/audio/speech` returned a 4.54 s WAV; the other speech checks used wrong paths and a wrong Audio8 id from the brief and were run again in Run 142b. See results/ab/.

## Run 142b (2026-12-15): speech at 04c41fdf

[Run 142b](../cloud/runs/2026-12-15-run142b-speech-rerun/SUMMARY.md) built 04c41fdf without CUDA on Ubuntu 24.04.5 (e2-standard-8). `cluaiz pull` installed Kokoro (`onnx-community/Kokoro-82M-v1.0-ONNX:uint8`) and Audio8 (`Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4`, 8 files). Audio8 over `POST /v1/audio/speech` returned HTTP 200 and a 3.85 s WAV at 44,100 Hz. The installed-package waveform test passed for both models (57,000 samples at 24,000 Hz and 88,064 samples at 44,100 Hz), the native Audio8 test passed (4 chunks, then cancellation and recovery at speed 1.5), and both Kokoro symbol and long-sentence tests passed (0 missing symbols; 901 tokens in 15 chunks). 7 of 7 checks passed.

