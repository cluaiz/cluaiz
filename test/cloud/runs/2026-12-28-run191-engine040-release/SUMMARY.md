# Run 191: Engine 0.4.0 before the release, on Linux, Windows and an NVIDIA GPU

2026-12-28. Branch `release/0.4.0`.

| Commit | What ran on it |
|---|---|
| 37fb9632 | every suite except the CEP contracts, the release builds, the live runs, the upgrades |
| 56f49528 | the CEP contracts. It adds one line to `test/cep/wave_b/Cargo.toml` and changes no code of the program |

| Machine | What it is |
|---|---|
| Linux | `cluaiz-r104`, 16 logical processors, no GPU, Ubuntu 24.04.5, rustc 1.100.1 |
| Windows | `cluaiz-win-build`, no GPU, rustc 1.94.1 |
| GPU | `cluaiz-l4b`, 8 logical processors, NVIDIA L4 (24 GB), CUDA 12.9 compiler, rustc 1.100.0 |

A home of its own for every run, port 8011, synthetic data.

## Tests

`cargo test --release --locked`, link time optimisation off, 16 codegen units; the llama, runtime, api, cmd and agents crates with `--no-default-features`. Passed, failed, ignored:

| Crates | Linux | Windows |
|---|---|---|
| llama-engine | 57, 0, 5 | 57, 0, 5 |
| cluaiz-runtime | 48, 0, 0 | 48, 0, 0 |
| cluaiz-api | 440, 0, 20 | 440, 0, 20 |
| cmd, cluaiz-automation-host | 83, 0, 1 | 84, 0, 1 |
| cluaiz-agents, onnx-engine | 521, 0, 17 | 520, 0, 16 |
| core, hw, models, plan, context, security, media, automation, builder | 478, 0, 15 | 477, 0, 15 |
| cluaiz-cep | 44, 0, 0 | 44, 0, 0 |
| CEP contracts (`test/cep/wave_b`) | 28, 0, 0 | 29, 0, 1 |
| **Together** | **1699, 0, 58** | **1699, 0, 58** |

On 37fb9632 the CEP contracts did not build on either system: `api/src/cep/roots.rs`, which they compile in, uses the crate `same-file`, and their `Cargo.toml` did not name it. 56f49528 names it.

## The release build, live

`cargo build --release --locked -p cmd` (GPU: with CUDA; Linux and Windows: `--no-default-features`). Each program prints `cluaiz 0.4.0 (beta)`. `scripts/live.py` starts it, uses it, stops it and starts it again.

| Machine | Chat model | Checks passed |
|---|---|---|
| GPU | qwen3.5-2b Q4_K_M | 37 of 37 |
| Linux | qwen3-4b Q4_K_M | 35 of 35 |
| Windows | qwen3-0.6b Q8_0 | 32 of 33 |

- Checked: chat, streamed chat, thinking, a tool call, a chat that the Engine keeps, an automation, notes, API keys (made, rotated, revoked, scopes), login on and off, and all of it after a restart. On the GPU and Linux also embeddings and speech, on the GPU also speech to text and that the model is in GPU memory (3 to 2166 MiB).
- The one failed check on Windows: the answer came with status 200, but the 0.6B model names Verona as the capital of Italy. Engine 0.3.0 gives the same answer with the same file.
- Speech on the GPU: the first request runs on the CPU while the Engine downloads the CUDA files. With the files there, the session runs on CUDA: 3.08 s with the load, then 0.19 s (`raw/speech-cuda.json`).
- Six minutes of chats, streamed chats, embeddings and speech at once on the GPU, 8 clients: 377, 377, 12973 and 416 requests, 0 failed. Memory 1630 to 1663 MiB, GPU memory 2220 MiB throughout.

## Upgrade

`scripts/upg.py`: the published program makes and uses a home, then the 0.4.0 program runs on it.

- **From 0.3.0:** 35 of 35 checks on Linux and on Windows. API keys keep working with their names and scopes, login stays on, and the chat, project, automation, note, prompt and settings are there. An old key can be rotated and revoked.
- **From 0.2.0:** notes, prompts and context settings are there. API keys, the login setting and chats of 0.2.0 are not taken over and have to be set up again. The same on Linux and Windows.

## Not tested

- macOS, Vulkan, AMD and Intel GPUs, a CUDA build on Windows.
- The packages that the release workflow builds, and the installer.
- The ignored tests: they need a model, a key, a database or a desktop.
- A soak longer than six minutes.
- The server logs and the raw files of the upgrade from 0.2.0 are not in this folder.

## Again

`scripts/linux_suites.sh <commit> <folder>` runs the Linux suites and the build. `scripts/live.py <cluaiz> <home> <out.json> [gpu]` needs a home with models; `scripts/upg.py <old> <new> <home> <out.json> <0.2.0|0.3.0>` and `scripts/soak.py <cluaiz> <home> <out.json> <minutes>` use it and must lie beside it.
