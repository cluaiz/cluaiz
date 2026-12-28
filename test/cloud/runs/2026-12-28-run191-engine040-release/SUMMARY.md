# Run 191: Engine 0.4.0 before the release, on Linux, Windows and an NVIDIA GPU

2026-12-28. Branch `release/0.4.0`.

| Commit | What ran on it |
|---|---|
| 69bd966d | Linux and Windows: every suite, the release builds, the live runs, the upgrades |
| 37fb9632 | the GPU: the CUDA build, the live run, speech and the six minutes of load |
| 3346c2fb | the agents group once more on Windows |

The release programs of Linux and Windows are built from 69bd966d. The commits after it change only release text, one test file and this record. Between 37fb9632 and 69bd966d the code of the program changes in one file, `security/src/permission_schema.rs`.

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
| cluaiz-api | 441, 0, 20 | 441, 0, 20 |
| cmd, cluaiz-automation-host | 83, 0, 1 | 84, 0, 1 |
| cluaiz-agents, onnx-engine | 521, 0, 17 | 520, 0, 16 |
| core, hw, models, plan, context, security, media, automation, builder | 483, 0, 15 | 482, 0, 15 |
| cluaiz-cep | 44, 0, 0 | 44, 0, 0 |
| CEP contracts (`test/cep/wave_b`) | 28, 0, 0 | 29, 0, 1 |
| **Together** | **1705, 0, 58** | **1705, 0, 58** |

### A test that did not return on Windows

In the first run of the agents group on Windows, `a_stop_ends_every_process_of_its_command_and_no_other` stood still for 37 minutes. Its helper processes look for the file `go` every 100 ms. The test wrote `go`, waited for one of them and deleted the files; a helper that looked after that ran on and held the output pipe. When that helper was ended by hand, the test returned at once and passed (`raw/windows-agents-held-up.log.gz`).

3346c2fb: the test waits until all three helpers have ended. One that is still there after 30 s is ended by the test, and the test fails. Every earlier check is unchanged. On Windows (`raw/windows-stop-test.txt`):

| Test file | A helper that | Result |
|---|---|---|
| before | looks every 5 s | not back after 180 s, one helper left |
| after | looks every 5 s | 3 of 3 passed, 11 s each, no helper left |
| after | never looks | failed after 39 s and names the helper, no helper left |
| after | looks every 100 ms, as committed | 30 of 30 passed, 9 to 10 s each, no helper left |

The whole agents group was then run again on Windows from 3346c2fb, without help: 520, 0, 16 in 562 s (`raw/windows-agents.log.gz`). On Linux this test is not compiled; the group with the changed file gives 521, 0, 17 there (`raw/linux-agents-3346c2fb.log.gz`).

## The release build, live

`cargo build --release --locked -p cmd` (GPU: with CUDA; Linux and Windows: `--no-default-features`). Each program prints `cluaiz 0.4.0 (beta)`. `scripts/live.py` starts it, uses it, stops it and starts it again.

| Machine | Chat model | Checks passed |
|---|---|---|
| GPU | qwen3.5-2b Q4_K_M | 37 of 37 |
| Linux | qwen3-4b Q4_K_M | 35 of 35 |
| Windows | qwen3-0.6b Q8_0 | 32 of 33 |

- Checked: chat, streamed chat, thinking, a tool call, a chat that the Engine keeps, an automation, notes, API keys (made, rotated, revoked, scopes), login on and off, and all of it after a restart. On the GPU and Linux also embeddings and speech, on the GPU also speech to text and that the model is in GPU memory (3 to 2166 MiB).
- The one failed check on Windows: the answer came with status 200, but the 0.6B model names Verona as the capital of Italy. The new program gives it each time it is asked, and Engine 0.3.0 gives the same answer with the same file.
- Speech on the GPU: the first request runs on the CPU while the Engine downloads the CUDA files. With the files there, the session runs on CUDA: 3.08 s with the load, then 0.19 s (`raw/speech-cuda.json`).
- Six minutes of chats, streamed chats, embeddings and speech at once on the GPU, 8 clients: 377, 377, 12973 and 416 requests, 0 failed. Memory 1630 to 1663 MiB, GPU memory 2220 MiB throughout.

## Upgrade

`scripts/upg.py`: the published program makes and uses a home, then the 0.4.0 program runs on it.

- **From 0.3.0:** 35 of 35 checks on Linux and on Windows. API keys keep working with their names and scopes, login stays on, and the chat, project, automation, note, prompt and settings are there. An old key can be rotated and revoked.
- **From 0.2.0:** 29 of 29 checks on Linux and on Windows, with a home that had login on and one that had it off. Login stays as it was, also after a save and a restart. Notes, prompts and context settings are there. The API keys of 0.2.0 end: they get 401. The session token opens the Engine, a key made with `tokens.create` works at once, and a key made with `cluaiz token create --name <name>` works after a restart. The old settings file is kept as `permission.json.broken`, and the log shows no key. Chats start new.

## Not tested

- macOS, Vulkan, AMD and Intel GPUs, a CUDA build on Windows.
- The packages that the release workflow builds, and the installer.
- The ignored tests: they need a model, a key, a database or a desktop.
- A soak longer than six minutes.
- The GPU on 69bd966d: its runs are of 37fb9632.
- The desktop App on an upgraded home, in this run.
- The server logs, and the script and raw files of the upgrade from 0.2.0, are not in this folder.

## Again

`scripts/windows_stop_test.ps1` is the test of the stop test: it needs the four versions of the file beside it. `scripts/linux_suites.sh <commit> <folder>` runs the Linux suites and the build. `scripts/live.py <cluaiz> <home> <out.json> [gpu]` needs a home with models; `scripts/upg.py <old> <new> <home> <out.json> <0.2.0|0.3.0>` and `scripts/soak.py <cluaiz> <home> <out.json> <minutes>` use it and must lie beside it.
