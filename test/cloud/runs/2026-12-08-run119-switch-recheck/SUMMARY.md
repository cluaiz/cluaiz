# Run 119 (2026-12-08): L4 GPU recheck of the model-switch fix

Google Cloud `cluaiz-32gb` (`us-central1-c`): `g2-standard-8` (8 vCPU, 32,099 MiB RAM), NVIDIA L4 23,034 MiB, driver `620.70.06`, Debian Linux `6.12.118+deb13-cloud-amd64` (`results/machine.txt`). Commit `7d9381f1831943c9f69d699b3ab11c7015c8c40e` (`feat/key-security`, `results/commit.txt`), incremental `cargo build -p cmd --release` (CUDA) in `5:58.33`, peak RSS `3,669,368` KB (`results/build.log:70,75,89`). Reused isolated home `~/r118/home`, port `8011`, `n_gpu_layers` `-1`, shell `ulimit -n` `1024` (`results/limits.txt`). Models: `qwen3-0.6b-gguf-Q4_K_M`, `qwen4-35b-a3b-gguf-UD-IQ2_XXS` (2-part split MoE). VM start took 12 attempts (`ZONE_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS` in `us-central1-c`). Initial boot came up on kernel `6.12.121+deb13-cloud-amd64` without NVIDIA kernel modules (`nvidia-smi` failed, tests fell back to CPU); rebooted via `grub-reboot` into `6.12.118+deb13-cloud-amd64` (`nvidia.ko.xz` present) and reran all tests on the L4 GPU. Total VM time `0.68` hours (`09:57:53Z` to `10:38:56Z`, ~$0.62 at $0.90/h).

## Results

| # | Test | PASS/FAIL | Key numbers | Raw file |
|---|---|---|---|---|
| 1 | `switch` (`serving.slots 8`, 10 rounds) | PASS | `20/20` switches (`10/10` `qwen4`), `726/726` user ok (`429=0`, `500=0`), `0` `No model loaded in EngineHost` | `results/switch_s8.out` |
| 2 | `switch` (`serving.slots 1`, 10 rounds) | PASS | `20/20` switches (`10/10` `qwen4`), `588/588` user ok (`429=0`, `500=0`), `0` `No model loaded in EngineHost` | `results/switch_s1.out` |
| 3 | `ladder_smoke` (`qwen3-0.6b`, `slots 8`, 1/8u) | PASS | `1u`: `298.25` t/s; `8u`: `433.55` t/s (`>= 400`), `0` errors, `38 [Batch]` lines | `results/ladder_q3_s8.out` |

## 1. Checker update (`scripts/check119.py`)

Updated `check_switch` from `check118.py` into `scripts/check119.py`: `ok` now requires `all(sw)` (every switch request succeeds), `u500 == 0` and `uother == 0` (HTTP 429 busy is counted and allowed; HTTP 500 or connection errors fail), plus `arch == 0`, `uarch == 0`, `after == before`, and `not leftovers`. Exits with code `1` on failure.

## 2. Split-MoE model switch under load (`switch_s8`, `switch_s1`)

4 concurrent users sent `qwen3-0.6b` requests while 10 rounds alternated switching to `qwen4-35b-a3b-gguf-UD-IQ2_XXS` and back (`check119.py switch`).

- **`serving.slots 8`** (`results/switch_s8.out:1-24`):
  - `20/20` switch requests ok (`10/10` `qwen4`: `59.56s` cold load in round 1, `4.13-4.47s` in rounds 2-10; `10/10` `qwen3`: `0.59-0.68s`).
  - `726/726` user requests ok (`user_429: 0`, `user_500: 0`, `user_other_err: 0`).
  - `0` `No model loaded in EngineHost` lines, `0` `general.architecture` lines, `0` `could not be read` lines in `results/server_switch_s8.log`; `registry_same: True`, `0` leftovers; `check119 exit 0`.
- **`serving.slots 1`** (`results/switch_s1.out:1-24`):
  - `20/20` switch requests ok (`10/10` `qwen4`: `4.22-4.79s`; `10/10` `qwen3`: `0.65-0.83s`).
  - `588/588` user requests ok (`user_429: 0`, `user_500: 0`, `user_other_err: 0`).
  - `0` `No model loaded in EngineHost` lines, `0` `general.architecture` lines, `0` `could not be read` lines in `results/server_switch_s1.log`; `registry_same: True`, `0` leftovers; `check119 exit 0`.

## 3. Same-model batching smoke (`ladder_smoke`)

`multi_load.py` on `qwen3-0.6b-gguf-Q4_K_M`, `slots 8`, `ctx_per_slot 2048`, 2 rounds per user level, `max_tokens 128`, `temperature 0` (`results/ladder_q3_s8.out:1-7`):

- `1` user: `298.25` total t/s (`309.5` p50 user t/s, TTFT p50/p95 `0.014s`, `0` errors in `2` requests).
- `8` users: `433.55` total t/s (`471.5` round 1, `395.6` round 2; `71.6` p50 user t/s, TTFT p50 `0.090s`, TTFT p95 `0.103s`, `0` errors in `16` requests).
- Server log (`results/server_ladder_q3_s8.log`): `38 [Batch]` lines. Meets the `>= 400` t/s pass threshold and matches run 115 (`435-460` t/s).

## Bugs found

None in Engine commit `7d9381f1`.

## Open

- On `cluaiz-32gb`, the default GRUB entry booted `6.12.121+deb13-cloud-amd64` which has no NVIDIA kernel modules installed (`nvidia.ko.xz` is only under `6.12.118` and `6.12.117`). `grub-reboot` was used for this run; future runs on `cluaiz-32gb` should either install NVIDIA/DKMS modules for `6.12.121` or set `6.12.118` as default in GRUB.

## How to rerun

On `cluaiz-32gb` (kernel `6.12.118`) with commit `7d9381f1` in `~/r104/src` and `~/r118/home` populated:

```bash
nohup bash ~/r119/scripts/pipeline119.sh > ~/r119/out/pipeline.log 2>&1 &
```
