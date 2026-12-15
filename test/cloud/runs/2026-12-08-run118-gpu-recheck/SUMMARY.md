# Run 118 (2026-12-08): L4 GPU recheck of the run 115 fixes

Google Cloud `cluaiz-32gb` (`us-central1-c`): `g2-standard-8` (8 vCPU, 32,099 MiB RAM), NVIDIA L4 23,034 MiB, driver 620.70.06, Debian Linux 6.12.118 (`results/machine.txt`). Commit `d21e5e964e7104dfc0c7f2418b3d9661718d2d51` (`results/commit.txt`), built with `cargo build -p cmd --release` (CUDA) in `39:33.87`, peak RSS `3,697,200` KB (`results/build.log:842,847,861`). Isolated home `~/r118/home`, port `8011`, `n_gpu_layers` `-1`, shell `ulimit -n` `1024` (Engine `Max open files`: soft `1024`, hard `524288` after `hwtest`, `results/limits.txt`). Models: `qwen3-0.6b-gguf-Q4_K_M`, `qwen3.5-2b-mtp-gguf-Q4_K_M`, `qwen4-35b-a3b-gguf-UD-IQ2_XXS`, `bge-small-en-v1.5-gguf-Q4_K_M`. VM start took 9 attempts due to `ZONE_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS`; run session VM time `2.30` hours (`04:29:38Z` to `06:47:50Z`, ~$2.07 at $0.90/h).

## Results

| # | Test | PASS/FAIL | Key numbers | Raw file |
|---|---|---|---|---|
| 1 | `hwtest` (`cluaiz-hw live_readings`) | PASS | `1 passed; 0 failed` in `0.11s` | `results/hwtest.out` |
| 2 | `fd` (500 chat + 500 tool, `qwen3-0.6b`) | PASS | `eventfd 6 -> 6 (max 6)`, `fds 53 -> 53`, `0` errors | `results/fd.out` |
| 3 | `soak` (initial run, symlinked `embedding`) | FAIL (setup) | `chat 564`, `tool 1724`, `embed 0/889010` (`outside its package`), `0` fd errors | `results/soak_before_embed_fix.out` |
| 4 | `soak` (rerun after copying `embedding` dir) | PASS | 30 min: `chat 678`, `tool 2055`, `embed 529809`, `0` errors, `eventfd` flat at `6` | `results/soak.out`, `results/soak_fds.txt` |
| 5 | `switch` (registry + `general.architecture`) | PASS | `0` `general.architecture` errors, `registry_same: True`, `0` leftovers | `results/switch.out` |
| 6 | `switch` (concurrent load to split MoE `qwen4`) | FAIL (bug) | `10/20` ok (`0/10` `qwen4` HTTP 500 `No model loaded in EngineHost`); users `835/840` | `results/switch.out`, `results/server_switch.log` |
| 7 | `ladder` (`qwen3.5-2b-mtp`, MTP on, slots 8) | PASS | `115.3 / 169.85 / 198.5 / 172.3` t/s (1/4/8/16u), `100 [Batch]`, `11 [MTP]` | `results/ladder_q35m_mtpon.out` |
| 8 | `ladder` (`qwen4-35b-a3b`, MTP on, slots 8) | PASS | `58.25 / 79.85 / 85.9 / 80.05` t/s (1/4/8/16u), `100 [Batch]`, `11 [MTP]` | `results/ladder_q4_mtpon.out` |
| 9 | `ladder` (`qwen4-35b-a3b`, MTP off, slots 8) | PASS | `63.6 / 130.6 / 112.55 / 80.0` t/s (1/4/8/16u), `118 [Batch]`, `1 [MTP]` | `results/ladder_q4_mtpoff.out` |
| 10 | `tools` (`parallel_tool_calls: true`, 5 seeds) | PASS | `qwen4` `5/5` off + `5/5` on; `qwen3.5-2b-mtp` `5/5` off + `5/5` on | `results/tools.out` |

## 1. Hardware probe (`hwtest`)

`cargo test --release -p cluaiz-hw live_readings` ran 1 test (`live_readings_leave_no_descriptor_open`), passed in `0.11s`, exit `0` (`results/hwtest.out:44-51`).

## 2. File descriptor leak (`fd`)

`check118.py fd` sent 500 chat requests + 500 tool requests to `qwen3-0.6b-gguf-Q4_K_M` (`slots 8`, `ctx_per_slot 2048`, `ulimit -n 1024`). `eventfd` stayed `6 -> 6` (max `6`), total `fds` stayed `53 -> 53`, `0` errors, `0` `Too many open files` lines (`results/fd.out:1-23`).

## 3. 30-minute mixed soak (`soak`)

- Initial run (`results/soak_before_embed_fix.out:62-63`): `chat 564` (0 errors, 76,320 tokens) and `tool 1724` (0 errors, `tool_calls_ok 1724`), `0` panics, `0` `Too many open files` lines, `eventfd` stayed `6` (`results/soak_fds_before_embed_fix.txt`). All `889,010` embedding requests failed with HTTP 500 `"Embedding file is outside its package"` because `run118.sh home` symlinked `~/r115/home/models/embedding` (`cp -rs`) and `model_registry.json` had stale `/r115/home/` paths under `capabilities.primary_file`.
- Rerun after replacing the `embedding` symlink with a real copy (`cp -rL`, 24 MB) and running `sed` to replace `/r115/home/` with `/r118/home/` in `model_registry.json` (`scripts/run118.sh` updated to match): `chat 678` (0 errors, 91,373 tokens), `tool 2055` (0 errors, `tool_calls_ok 2055`), `embed 529809` (0 errors), `0` panics, `0` `Too many open files` lines (`results/soak.out:62-63`). Process RSS stayed `966-1009` MB, VRAM stayed `4558-4568` MiB, `fds` stayed `61-70` and `eventfd` stayed `6` across all 30 minutes (`results/soak_fds.txt:1-31`).

## 4. Split-MoE model switch under load (`switch`)

4 concurrent users sent `qwen3-0.6b` requests while 10 rounds alternated switching to `qwen4-35b-a3b-gguf-UD-IQ2_XXS` and back (`results/switch.out:1-24`).
- Registry integrity passed: `0` `general.architecture` errors, `0` `could not be read` lines in `results/server_switch.log`, `registry_same: True`, `0` `.broken-` or `.tmp` leftovers, `835/840` user requests ok (`5` failed with HTTP 500 `"Model/configuration changed before execution; retry"`).
- Switching to `qwen4` failed `10/10` rounds (`switch requests ok 10/20`): every `qwen4` request returned HTTP 500 `"No model loaded in EngineHost"` (`results/switch.out:2,4,6,8,10,12,14,16,18,20`).

## 5. Multi-user batching ladder (`ladder`)

`multi_load.py`, `slots 8`, `ctx_per_slot 2048`, 2 rounds per user level, `max_tokens 128`, `temperature 0`:
- `qwen3.5-2b-mtp-gguf-Q4_K_M` (`CLUAIZ_MTP=on`, `results/ladder_q35m_mtpon.out`):
  - 1 user: `115.3` total t/s (`118.75` p50 user t/s, TTFT p50 `0.036s`, 0 errors)
  - 4 users: `169.85` total t/s (`80.8` p50 user t/s, TTFT p50 `0.977s`, 0 errors)
  - 8 users: `198.5` total t/s (`35.95` p50 user t/s, TTFT p50 `1.152s`, 0 errors)
  - 16 users: `172.3` total t/s (`24.95` p50 user t/s, TTFT p50 `1.218s` / p95 `6.690s`, 0 errors)
  - Server log: `100 [Batch]` lines, `11 [MTP]` lines.
- `qwen4-35b-a3b-gguf-UD-IQ2_XXS` (`CLUAIZ_MTP=on`, `results/ladder_q4_mtpon.out`):
  - 1 user: `58.25` total t/s (`60.0` p50 user t/s, TTFT p50 `0.084s`, 0 errors)
  - 4 users: `79.85` total t/s (`35.3` p50 user t/s, TTFT p50 `2.577s`, 0 errors)
  - 8 users: `85.9` total t/s (`15.8` p50 user t/s, TTFT p50 `2.861s`, 0 errors)
  - 16 users: `80.05` total t/s (`11.9` p50 user t/s, TTFT p50 `2.883s` / p95 `15.564s`, 0 errors)
  - Server log: `100 [Batch]` lines, `11 [MTP]` lines.
- `qwen4-35b-a3b-gguf-UD-IQ2_XXS` (`CLUAIZ_MTP=off`, `results/ladder_q4_mtpoff.out`):
  - 1 user: `63.6` total t/s (`66.25` p50 user t/s, TTFT p50 `0.077s`, 0 errors)
  - 4 users: `130.6` total t/s (`38.2` p50 user t/s, TTFT p50 `0.438s`, 0 errors)
  - 8 users: `112.55` total t/s (`16.3` p50 user t/s, TTFT p50 `0.840s`, 0 errors)
  - 16 users: `80.0` total t/s (`10.95` p50 user t/s, TTFT p50 `10.201s` / p95 `12.963s`, 0 errors)
  - Server log: `118 [Batch]` lines, `1 [MTP]` line.

## 6. Parallel tool calls (`tools`)

`check118.py tools`, `slots 4 x 4096`, `parallel_tool_calls: true`, `temperature 0`, seeds `1-5`, prompt asking for weather in Paris and Tokyo (`results/tools.out`):
- `qwen4-35b-a3b-gguf-UD-IQ2_XXS`: `5/5` stream off, `5/5` stream on (`results/tools.out:1-11`).
- `qwen3.5-2b-mtp-gguf-Q4_K_M`: `5/5` stream off, `5/5` stream on (`results/tools.out:12-22`).

## Bugs found

1. **Concurrent model switch race (`No model loaded in EngineHost`)**: In `switch`, when `qwen4` finishes loading (~60s) while 4 `qwen3` clients keep sending requests, a `qwen3` request unloads `qwen4` within ~95-105 ms before the `qwen4` request begins execution, causing all `10/10` `qwen4` switch requests to fail with HTTP 500 `{"error":{"message":"No model loaded in EngineHost","type":"engine_error","code":null}}`. Note that `check118.py switch` still printed `PASS` because its pass condition only checked `general.architecture` errors and registry equality.
   - Evidence: `results/switch.out:2,4,6,8,10,12,14,16,18,20`, `results/server_switch.log:825-827` (round 1: loaded `05:58:00.834230Z`, unloaded `05:58:00.939300Z`, preflight finished `05:58:00.945936Z`), `results/server_switch.log:1836-1837`, `3397-3398`, `4373-4374`, `5517-5518`, `6917-6918`.

## Open

- Investigate and fix the concurrent model-switch unload race (`No model loaded in EngineHost`) and tighten `check118.py switch` so `0/10` failed switches cannot print `PASS`.
- Note on `run118.sh`: updated `home)` locally so `embedding` is copied (`cp -rL`) rather than symlinked (`cp -rs`), avoiding `"Embedding file is outside its package"`.

## How to rerun

On `cluaiz-32gb` with commit `d21e5e96` built in `~/r104/src` and `~/r118/home` populated:

```bash
STEPS="hwtest fd soak switch ladq35m ladq4 ladq4off tools" nohup bash ~/r118/scripts/pipeline118.sh > ~/r118/out/pipeline.log 2>&1 &
```
