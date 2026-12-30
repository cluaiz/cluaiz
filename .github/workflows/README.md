<!-- name: .github/workflows
description: The CI and release workflows: what each one builds, tests and publishes. -->

# CI and release workflows (`.github/workflows/`)

![The release ships a core and GPU packs; the installer adds one pack chosen from the GPU: CUDA 13 or 12, Vulkan, Metal in the macOS core, or CPU only](../../docs/assets/get-started/install-packs.png)

This document is the entry point for the CI/CD pipeline. The full job list, file names and smoke test are in [docs/deployments/cicd.md](../../docs/deployments/cicd.md); hardware and OS coverage is in [docs/deployments/platforms.md](../../docs/deployments/platforms.md).

---

## 1. Core and GPU drivers

A release is one **core** per platform plus optional **GPU drivers**, the layout llama.cpp itself ships:

| Part | Contents | Built by |
|:---|:---|:---|
| **Core** | `cluaiz` CLI + API + engine, llama.cpp with every CPU variant (`GGML_CPU_ALL_VARIANTS`), ONNX Runtime for CPU (and DirectML on Windows). Links no GPU runtime, so it starts on any machine. On Windows `ggml-base` and the CPU variants are built with the runner's LLVM (clang, Ninja, LLVM OpenMP, whose `libomp.dll` ships in the core) as llama.cpp's own release builds them; `CLUAIZ_REQUIRE_LLVM_CPU=1` stops the build rather than ship MSVC-built ones (`engine/llama/README.md`, "Why Cluaiz was slower than llama.cpp on Windows"); a step before the build ("Check LLVM OpenMP") prints `clang --version` and fails at once, naming the file, when `C:/Program Files/LLVM/bin/libomp.dll` or `C:/Program Files/LLVM/lib/libomp.lib` is missing. The step always installs LLVM 22.1.8 with choco first (the windows-2022 image has 20.1.8, but `engine/llama/build.rs` is tuned to clang 22 and llama.cpp's own Windows release uses 22.1.8), so every release builds with the same clang; not yet confirmed by a GitHub run. | `release.yml` → `core` |
| **GGUF drivers** | One ggml backend library (`ggml-cuda` for CUDA 12 and 13, `ggml-vulkan`) from the same pinned fork commit, loaded by the core at start (`GGML_BACKEND_DL`), plus the redistributable CUDA runtime (`cudart`, `cuBLAS`). | `cluaize-llama-driver.yml` |
| **ONNX drivers** | ONNX Runtime's CUDA provider for CUDA 12 and 13, from Microsoft's signed NuGet packages of the version the core links (CUDA 13 from nuget.org, CUDA 12 from Microsoft's onnxruntime-cuda-12 feed), each checked against a SHA-256 pinned in the workflow; a new ONNX Runtime version needs new values there. Until 0.1.0 they came from github.com/microsoft/onnxruntime releases, which returns 404 since 2026-11-30. cuDNN is downloaded by the engine on first use. | `cluaize-onnx-driver.yml` |

The display driver of the GPU itself is never shipped: it comes from NVIDIA, AMD or Intel.

---

## 2. One release page: `release.yml`

- **Only by hand**: pushes and pull requests never start a build.
- **Run workflow** (manual, a version that equals `[workspace.package] version` in `Cargo.toml`; a first job checks it) builds the core for every platform, runs the smoke test (no GPU, fresh home, pull + answer), calls `cluaize-llama-driver.yml` and `cluaize-onnx-driver.yml` and publishes everything on one GitHub release `v<version>` with `SHA256SUMS.txt`. Each driver workflow can also be run alone to build its drivers without a release.
- **All or nothing** (owner, 2026-11-30): the release is published only when every core (Windows, Linux x64, Linux ARM64, macOS) and every driver job passed. A failed or cancelled job publishes nothing; fix it and run again. Until 0.2.0, Linux ARM64, macOS and the drivers could fail and the release went out without them.

The installers (`install.sh`, `install.ps1`) read `SHA256SUMS.txt` from the release, download only the files for the machine, and refuse any file whose checksum does not match.

On Windows, each smoke-test Engine command runs through `run_clean_windows.ps1`: only the package folder and Windows system DLL locations are available, without developer tools on PATH. This catches runtime libraries accidentally supplied by the build runner. Cluaiz downloads models through Rust/rustls; its native llama.cpp build disables the separate OpenSSL-based HTTPS helper.

The older split workflows (`cluaize-cmd`, `-engine`, `-kernel-*`, `publish-registry`) and their registry scripts were removed: they built package names that no longer exist and never produced a release.

---

## 3. Release notes

The release page text comes from `.github/release-body.md`: the version's changelog entry, links to the full release notes (`.github/release-notes.md`, every commit) and the changelog, and the install commands and which file each machine needs. Release Drafter was removed: it ran on every push but builds its changelog only from pull requests, which this repository does not use.

---

## 4. Decisions and why

| Decision | Why | Alternative not taken |
|---|---|---|
| File names and matrix structure stay fixed once released | the installers find packs by name (for example `cluaiz-0.1.0-linux-x64-llama-cuda12.tar.gz`) | rename freely |
| Each GPU driver builds in its own job; the release job collects what built | a failing driver must not block the core release | one job for everything |
| `rust-tests.yml` runs only the crates that build without native backends | an answer in minutes; `engine-tests.yml` runs beside it with every crate | one workflow that answers only after the llama.cpp build |
| CEP tests run with one test thread | the event bus is shared by the process, so parallel tests could see each other's events (the flaky events test) | a bus per test |
| Windows CUDA drivers keep the pinned toolkit action (12.4, 13.4) and add the NVML headers of the same toolkit release in their own step | llama.cpp b13004 includes `nvml.h` in `ggml-cuda` (upstream 2cbfc3cf); the 0.3.0 release run 49710092865 failed in Build for both Windows CUDA jobs while Linux (full CUDA images) and Vulkan built. `install.ps1` checks packs against 12.4 and 13.4 | move the action pin to the submodule commit, which replaces 13.4 with 13.5 and needs installer changes |
| Release page from `.github/release-body.md` (full commit list in `.github/release-notes.md`), Release Drafter removed | Release Drafter builds its changelog from pull requests, which this repository does not use | Release Drafter |

## 5. What runs where (2026-11-21)

| Workflow | Runs |
|---|---|
| `release.yml` | the core and pack builds, `test/workflows/test_clean_windows_runtime.py`, `.github/scripts/smoke_test.sh` with a small model |
| `cluaize-llama-driver.yml`, `cluaize-onnx-driver.yml` | the GPU driver packs |
| `installer-smoke.yml` | `install.sh` on a GitHub macOS runner, started by hand (`workflow_dispatch`, a release version as input) |
| `docs-check.yml` | `docs/tools/check_docs.py` (registry, links, anchors) and `docs/tools/check_calls.py` (the calls of earlier releases still work) |
| `pr-check.yml` | on every pull request from outside the maintainers: every section of `.github/pull_request_template.md` filled, an issue linked, the status says "tested and working" or "partly tested", at most 800 changed lines, and one open pull request until a first one is merged (`CONTRIBUTING.md`). It reads only the pull request's data, never its code. Tested 2026-12-01 against four sample pull requests (empty template, filled, 900 lines, owner): failed, passed, failed, skipped |
| `rust-tests.yml` | `cargo test` for the crates that build without llama.cpp or ONNX Runtime (core, hardware, models, plan, context, CEP, security, media, automation, builder) and the CEP file-method contracts; on every push to `main` and pull request. Added 2026-11-21; its first three runs failed in the CEP contracts step (`rfd` needed libwayland-client), fixed by turning on `wayland-sys`'s `dlopen` feature in `test/cep/wave_b/Cargo.toml` |
| `engine-tests.yml` | on every push to `main` that changes more than documents, and by hand: the whole Engine on `ubuntu-24.04`, `windows-2022` and `macos-15`, without a GPU driver (macOS with Metal, as the release builds it). Every crate's tests except `ffi` and `plugin_testing` (llama, onnx, runtime, api, agents, automation and cmd included), then the built program: HTTP (`test/cep/journeys.py`), MCP (`mcp_journey.py`), a small model downloaded and answering (`smoke_test.sh`), on Linux the homes of earlier releases (`test/cep/saved_home/`), on Windows the file, system and tool calls (`test/cep/wave_b/`). Link time optimisation is off here, because it would run for every test file. The crate tests write to a file instead of a pipe: a program that a test leaves running keeps a pipe open, and the step would not end. When they run longer than 20 minutes the step stops and "What failed" lists the programs that still ran. `PYTHONUTF8` is on because the checks print arrows, which the code page of the Windows runner cannot write (run 52732229291) |
| `os-sandbox.yml` | `agents/tests/os_sandbox_real.rs` (the real OS sandbox checks: workspace writable, home and secrets hidden, network on and off) on `macos-15` (sandbox-exec) and `ubuntu-24.04` (bubblewrap with the AppArmor profile from run 28); on pushes that change `agents/src/execution/` and by hand. Windows (AppContainer) needs the cluaiz binary as helper and is tested by hand (run 27). Added 2026-11-22, not run on GitHub yet |

## 6. Pending

| Item | Why it matters | Needs |
|---|---|---|
| `engine-tests.yml` leaves out `ffi` | it turns the CUDA feature on through `cluaiz-api`, and the runners have no CUDA | a build of `ffi` without the default features |
| No GPU test on GitHub | GitHub's runners have none; GPU runs are made on cloud machines | a runner with a GPU |
| `test/workflows/` installer tests fail against the current installers and are not in any workflow | they protect nothing today | see `test/workflows/README.md` |
