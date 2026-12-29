# Run 192: Engine 0.4.0 with storage usage and the bin, on Linux, Windows and an NVIDIA GPU

2026-12-29. Branch `release/0.4.0-safe`.

| Commit | What ran on it |
|---|---|
| d316caf5 | Linux: every suite, the release build, the live runs, the upgrade |
| f5f40afb | Windows: the same; the GPU: the CUDA build, the live runs and the six minutes of load |

Between the two only the Linux part of `engine/core/src/delete.rs` changes, which Windows does not compile, and its text. The machines had the code before it was committed (f5f40afb is tree `1b616907` without the tracked `.pyc` files).

What is new since [Run 191](../2026-12-28-run191-engine040-release/SUMMARY.md): `storage.usage`, the setting `delete.mode`, and deletes that go into the Recycle Bin or Trash (models, files, artifacts, chats, tools, automations).

| Machine | What it is |
|---|---|
| Linux | `cluaiz-r104`, 16 logical processors, no GPU, rustc 1.100.1 |
| Windows | a copy of `cluaiz-win-build`, 16 logical processors, no GPU, rustc 1.94.1 |
| GPU | `cluaiz-l4b`, 8 logical processors, NVIDIA L4 (24 GB), CUDA 12.9 compiler, rustc 1.100.0 |

A home of its own for every run, port 8011, synthetic data.

## Tests

`cargo test --release --locked`, link time optimisation off, 16 codegen units; the llama, runtime, api, cmd and agents crates with `--no-default-features`. Passed, failed, ignored:

| Crates | Linux | Windows |
|---|---|---|
| llama-engine | 57, 0, 5 | 57, 0, 5 |
| cluaiz-runtime | 48, 0, 0 | 48, 0, 0 |
| cluaiz-api | 485, 0, 20 | 483, 0, 20 |
| cmd, cluaiz-automation-host | 90, 0, 1 | 91, 0, 1 |
| cluaiz-agents, onnx-engine | 527, 0, 17 | 526, 0, 16 |
| core, hw, models, plan, context, security, media, automation, builder | 495, 0, 16 | 493, 0, 16 |
| cluaiz-cep | 43, 0, 0 | 43, 0, 0 |
| CEP contracts (`test/cep/wave_b`) | 28, 0, 0 | 29, 0, 1 |
| **Together** | **1773, 0, 59** | **1770, 0, 59** |

The documentation check on Linux: 373 pages, 0 problems; `openrpc.json` matches the 205 methods of the running server.

## The release build, live

| Check | Linux | Windows | GPU |
|---|---|---|---|
| `live.py`: chat, tools, notes, an automation, API keys, login, a restart | 35 of 35 | 32 of 33 | 37 of 37 |
| `storage_live.py`: usage; a model and a chat deleted into the bin, put back and used again without a restart | 18 of 18 | 18 of 18 | 18 of 18 |
| `win_bin.py`: the Recycle Bin of Windows | | 11 of 11 | |
| `upg.py`: a home of the published 0.3.0 | 35 of 35 | 35 of 35 | |

- The failed check on Windows is the one that failed in Run 191 with the same 0.6B model: the chat answers with status 200, and the check does not accept the text.
- **Recycle Bin:** a file and a folder went in and came back with their content. A file of 90 GB is larger than the bin: with `mode: "bin"` the answer is `no_bin` and the file stays, without a mode it goes permanently. A file that another program holds open stays, with an error.
- **Six minutes of load on the GPU**, 8 clients: 372 chats, 372 streamed chats, 13077 embeddings and 1371 speech requests, 0 failed. Memory 2166 to 2215 MiB, GPU memory 2790 MiB throughout.

## What the runs found

The first state (fa7928db) passed 1767 tests on Linux and did not compile on Windows: `delete.rs` used an error that the `trash` crate has only on Linux. An independent reading of the code found the next three, and a second one the two after them. All are in d316caf5.

| Fault | Now |
|---|---|
| Windows: an unknown error of the bin (`0x80270035`) counted as "no bin", so a delete without a mode went on permanently | an error; only `0x80270036`, `37`, `38` and `3A` mean "no bin" |
| Linux: a thing on another disk was copied into the bin of the home | the bin of its own disk, else "no bin" |
| `models.discard` could delete a running download that was named by its folder | refused while it runs |
| Linux: on a disk that shows every file as root's (NTFS, exFAT) the second delete went on permanently | asked is what can be written, not who owns it |
| Linux: a thing on another disk whose folder cannot be changed was copied and emptied, and then an error came | refused before anything moves |
| Windows: `storage.usage` showed no disk | shown |
| Windows: the test of an item with a file of the user in its folder expected a machine without a bin | the test asks for `permanent`; its checks are unchanged |

`a_stop_ends_an_open_approval_and_a_running_command` failed once on Windows (4.1 s, limit 3 s) while a release build ran beside it. It passed alone and in the complete run.

## Not tested

- macOS: `delete.rs` was type checked for `aarch64-apple-darwin` (`scripts/maccheck.sh`), nothing ran on a Mac.
- Vulkan, AMD and Intel GPUs, a CUDA build on Windows.
- The packages of the release workflow, and the installer.
- The bin of a Linux desktop session: the runs used a Trash folder in the home of the test.
- A bin on a network drive, and a real NTFS or exFAT disk on Linux. A second disk was tried with `/dev/shm` (`raw/linux-second-disk.txt`, `scripts/disk2.sh`).
- The GPU on d316caf5: its runs are of f5f40afb.
- The upgrade from 0.2.0 (last in Run 191), and speech and embeddings on Windows.
- The ignored tests: they need a model, a key, a database or a desktop.

## Known

- `models.delete` with `mode: "bin"` unloads a loaded model that is too large for the bin of Windows, and then answers `no_bin`. The files stay.
- `fs.delete` of a folder that holds a project of another person counts as the caller's.

## Again

`scripts/linux_suites.sh` and `scripts/windows_suites.ps1` are the test groups, `scripts/windows_live.ps1` the live checks of Windows; their paths are those of the machines. `storage_live.py <cluaiz> <home> <out.json>` and `win_bin.py <cluaiz.exe> <home> <out.json>` need a home with a chat model and must lie side by side.
