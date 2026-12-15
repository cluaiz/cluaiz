# Run 141 (2026-12-15): beta verification at ded35623

Source: `ded35623` (full id in `results.json`), llama.cpp submodule `066fed9d2b6d`. The run was made
before the 2026-12-15 message cleanup, when this commit carried the id `71b60807`; the source tree is
identical (`git diff 71b60807 ded35623` is empty). The folder, file names and recorded ids were changed
to the new id afterwards. `archive_sha256` in `results.json` is the hash of the archive made under the
old id: `git archive` writes the commit id into the archive header, so an archive made today has another
hash with the same files.

Machines: `cluaiz-r104` (Ubuntu 24.04.5, e2-standard-8, 31 GiB, no GPU) and `cluaiz-32gb`
(Debian 13, g2-standard-8, NVIDIA L4, driver 620.70.06). Both VMs were stopped at the end.

| Check | Machine | Result | Evidence |
|---|---|---|---|
| CPU build, `--no-default-features` | r104 | PASS, exit 0, 15 m 22 s | `results_cpu/build.log` |
| `cluaiz-agents` | r104 | 306 passed, 0 failed, 6 ignored | `results_cpu/test_cluaiz_agents.log` |
| bwrap probe and `os_sandbox_real` | r104 | FAIL: `setting up uid map: Permission denied` (host AppArmor user namespace policy) | `results_cpu/bwrap_probe.txt` |
| automation host | r104 | 4 passed, 0 failed | `results_cpu/test_automation_host.log` |
| `cluaiz-runtime --no-default-features` | r104 | 26 passed, 0 failed | `results_cpu/test_cluaiz_runtime.log` |
| context overlap unit tests | r104, 32gb | 7 passed on each | `results_*/test_context_overlap_unit*.log` |
| live context overlap, Qwen3 1.7B Q8_0, 3 pairs | r104 | PASS: each request got only its own context report | `results_cpu/cpu_context_overlap.json` |
| beta regression and SQLite copy | r104 | PASS: `not_copied: []`; notes, project, automation and 12 session messages present after both switches | `results_cpu/beta_regression.json` |
| bwrap probe and `os_sandbox_real` | 32gb | PASS: bwrap 0.12.0 exit 0; 2 passed (`real_confinement`, `git_hooks_are_read_only`) | `results_gpu/test_os_sandbox_real_deb13.log` |
| `cluaiz-agents` | 32gb | 306 passed, 0 failed, 6 ignored | `results_gpu/test_agents_deb13.log` |
| CUDA build | 32gb | PASS, exit 0, 36 m 28 s | `results_gpu/build_gpu.log` |
| ONNX CUDA provider | 32gb | 1 passed, cuDNN 9.13.0.50 | `results_gpu/test_onnx_cuda_ep.log` |
| live context overlap, Phi-4 mini Q4_K_M, 3 pairs | 32gb | PASS | `results_gpu/gpu_context_overlap.json` |
| speed against 0.2.0 | 32gb | see below | `results_gpu/ab/` |
| Kokoro and Audio8 speech | 32gb | BLOCKED: only short names were tried; see below | `results_gpu/speech_setup.log` |

## Speed against 0.2.0

Qwen3-30B-A3B-Instruct-2507 Q4_K_M, free VRAM held near 8 GB by a filler process (`hog.log`), the
Engine in a cgroup with `MemoryMax=12288M` and no swap. Three rounds per build, run one after the other.
The 0.2.0 binary prints `cluaiz 0.2.0 (alpha)`; both binary hashes are in `ab_binaries_sha256.txt`.

| Measure (mean of 3) | 0.2.0 | ded35623 | Change |
|---|---:|---:|---:|
| bench pp512, t/s | 21.46 | 21.46 | 0 |
| bench tg128, t/s | 10.11 | 9.76 | -3.5% |
| bench tg400, t/s | 27.64 | 27.94 | +1.1% |
| serve, 792-token prompt: first token, ms | 81,492 | 79,197 | 2.8% faster |
| serve, 792-token prompt: 128 tokens of answer, t/s | 19.6 | 17.7 | -9.7% |
| serve, 792-token prompt: total, ms | 88,016 | 86,418 | 1.8% faster |
| serve, 523-token prompt: first token, ms | 35,758 | 33,584 | 6.1% faster |

The answer speed in serving was within 0.5% across the three rounds of each build, so the -9.7% is not
round-to-round noise. The two server logs differ in the llama.cpp build: the new one prints
`rs_replay = false` and reserves a larger graph (`max_nodes` 5,400 and 6,168 against 4,632). Whether
the slower answer comes from the llama.cpp update or from Engine code is not known from this run.

`models.load` returned -32602 because the script sent `model_id` instead of `model`, so the first
serve request of each round loaded the model (about 112 s, in `model_load_ms`) and the 523-token
request ran with the model already loaded.

## Notes

- Both live overlap servers ran with `n_seq_max = 1`, so the two requests were decoded one after the
  other inside llama.cpp. The check covers that each request keeps its own context report.
- The tools model did not call `task_update` because no task was open in the chat; the Engine offers
  that tool only while a task is open (`api/src/handlers/chat/preflight/tools.rs`, `task_tool`).
- Speech: the catalogue does not list Kokoro or Audio8, and the Engine's pull error asks for the full
  Hugging Face repository ID. The full IDs, `onnx-community/Kokoro-82M-v1.0-ONNX:uint8` (pulled in
  Run 84) and `Edge0-AI/Audio8_TTS`, were not tried.

## Rerun

The scripts in `scripts/` keep the commands from the VMs, with user paths replaced by `<user>`. Use an
isolated `CLUAIZ_HOME` and port 8011, and send `model` (not `model_id`) to `models.load`.
