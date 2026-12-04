# Run 89 (2026-12-02): released Engine 0.2.0 vs official llama.cpp, MoE model larger than VRAM + RAM, with recordings

## Question

Does the public Engine 0.2.0 release, with its default settings, still beat official llama.cpp (latest build,
its best setting: the same placement and the same MoE cache) on a MoE model that does not fit in VRAM + RAM?
Run 48 measured this on Qwen3.6 35B A3B with a development build. This run uses the released binaries, a second
model that many people run (Qwen3-30B-A3B), a fresh llama.cpp, and records a side-by-side screen capture.

## Setup

| Item | Value |
|---|---|
| Machine | GCP `g2-standard-8`: NVIDIA L4 (22.5 GB), 8 vCPU, 31 GB RAM, Ubuntu 24.04, kernel 7.0.0-1018-gcp, balanced persistent disk (not NVMe). Spot at first; it was preempted after 16 minutes during the llama.cpp build, then switched to standard provisioning and started again |
| VRAM | `vram_hog.py 0 8` held 13.84 GB, about 8 GB left (`results/hog.log`) |
| RAM | every run in its own `systemd-run --scope -p MemoryMax=12288M -p MemorySwapMax=0` cgroup; page cache dropped before every run |
| Model | `unsloth/Qwen3-30B-A3B-Instruct-2507-GGUF`, `Qwen3-30B-A3B-Instruct-2507-Q4_K_M.gguf`, 18,556,686,752 bytes (`results/model_files.txt`) |
| Cluaiz | public release v0.2.0: `cluaiz-0.2.0-linux-x64`, `-llama-cuda12` and `-cudart12` packs, SHA256 checked against the release's `SHA256SUMS.txt` (`results/r89setup.log`); `cluaiz 0.2.0 (alpha)` |
| llama.cpp | official `ggml-org/llama.cpp` tag `b12925`, commit `58bd04a` (2026-12-01), built with `-DGGML_CUDA=ON -DCMAKE_CUDA_ARCHITECTURES=89` |
| Cluaiz plan (default) | `n_gpu_layers = -1, n_cpu_moe = 48, n_ctx 16384, KV f16`, MoE cache 4544.65 MiB for 16740 MiB of host experts, 80% of the misses on the CPU; expert prefetch on by the Auto rule ("Expert prefetch : on, at most 4.44 GB per MoE cache upload") (`results/plans.txt`, `results/r1_C-auto.log`) |
| llama.cpp settings | the same placement: `-ngl 99 -ncmoe 48 -fa auto -t 4`, f16 KV, `-c 16384`; with the MoE cache: `--moe-cache-mib 4545 --moe-cache-cpu-share 0.8` |
| Threads | 4 everywhere |
| Prompts | `cmd/src/cli/data/bench_mtp_prompts.json` (code, chat, list, long), greedy, thinking off, then two long prompts for prompt speed (520 / 2156 tokens in cluaiz serve, 523 / 2161 in llama-server) |
| Scripts | `test/cloud/remote/ssd_prefetch/run_case_g.sh` (with `ID`, `BASE_HOME`, `NCMOE` from the environment), `fair_client.py`, `demo_record.sh`, `stream_view.py`, `rec_cast.py`, `cep_load.py`; environment in `results/env.sh` |
| Rounds | 3, the order rotated each round |

Configurations: `L-serve` llama-server defaults; `L-serve-mc` llama-server with the same MoE cache (its best
setting here); `C-auto-serve` `cluaiz serve` with no setting (what a user gets); `C-serve` the same with
`CLUAIZ_EXPERT_PREFETCH=off`; `L-bench` llama-bench; `C-auto` `cluaiz bench` with no setting.

## 1. Real test: one server load, the four prompts in order (generation t/s, median of 3, range)

| Config | code | chat | list | long |
|---|---|---|---|---|
| C-auto-serve (Cluaiz default) | **4.32** (4.08-4.49) | **19.49** (19.39-22.47) | **9.65** (9.32-10.24) | **20.00** (18.18-20.10) |
| C-serve (prefetch off) | 4.15 (4.09-4.18) | 16.08 (15.07-16.35) | 8.12 (7.99-8.32) | 14.32 (13.98-14.51) |
| L-serve-mc (llama.cpp, same cache) | 3.76 (3.54-3.89) | 14.29 (13.48-15.22) | 8.09 (7.62-8.12) | 12.17 (11.77-12.37) |
| L-serve (llama.cpp defaults) | 3.07 (3.01-3.19) | 9.36 (7.88-9.36) | 6.44 (6.37-6.62) | 8.96 (7.44-9.12) |

| Ratio of medians | code | chat | list | long |
|---|---|---|---|---|
| Cluaiz default / llama.cpp same cache | 1.15x | 1.36x | 1.19x | 1.64x |
| Cluaiz default / llama.cpp defaults | 1.41x | 2.08x | 1.50x | 2.23x |
| Cluaiz prefetch off / llama.cpp same cache | 1.10x | 1.13x | 1.00x | 1.18x |

Prompt speed in the same serve runs (after the four prompts, t/s): pp512 Cluaiz 16.05, llama.cpp with the cache
18.06 (0.89x), llama.cpp defaults 11.23; pp2048 Cluaiz 115.25, llama.cpp with the cache 68.86, defaults 24.48.
These two rows run after the four prompts, so the page cache already holds experts; they are not cold numbers.

The first prompt after a load (code) is slow for every configuration (3.1-4.5 t/s): the experts it needs are
read from the disk for the first time.

## 2. Benchmark: llama-bench vs cluaiz bench (t/s, median of 3)

| Config | pp512 | pp2048 | tg128 |
|---|---|---|---|
| C-auto (`cluaiz bench`, default) | 15.98 (14.79-18.09) | 14.28 (14.15-14.77) | 15.61 (15.33-15.77) |
| L-bench (`llama-bench`, same placement, no cache) | 12.27 (12.00-15.22) | 13.86 (13.36-17.31) | 7.98 (7.54-8.67) |

`L-bench-mc` failed in all 3 rounds: this llama-bench build rejects the flag ("error: invalid parameter for
argument: --moe-cache-mib", `results/r1_L-bench-mc.log`); in this build the MoE cache is a llama-server
option only. So the benchmark compares Cluaiz's default with llama.cpp without its cache (tg128 1.96x), and the
fair comparison with the same cache is the real test in section 1.

## 3. Screen recordings (side by side)

`demo_record.sh`: for each take, drop the page cache, load the server (llama-server with the same cache;
cluaiz serve with its defaults, loaded by CEP `models.load` first, as llama-server loads at start), one warm-up
request (code prompt, 64 tokens, not recorded), then the recorded request (chat prompt, 256 tokens), streamed
by the same client with the same speed formula. Order L, C, C, L.

| Take | Load | First token | Tokens | Generation t/s (client) | Server's own t/s |
|---|---|---|---|---|---|
| d1_L llama.cpp | 120 s | 18.7 s | 165 | 13.43 | 13.33 |
| d1_C Cluaiz | 139 s | 13.2 s | 165 | 11.08 | 11.10 |
| d2_C Cluaiz | 137 s | 11.0 s | 165 | 11.55 | 11.49 |
| d2_L llama.cpp | 120 s | 18.2 s | 165 | 12.25 | 12.21 |

In the recordings Cluaiz shows the first token 5-7 s earlier and finishes the answer first (total about 25-28 s
against about 31 s), but llama.cpp generates faster once it starts (12.3-13.4 against 11.1-11.6 t/s). This is
the opposite of the serve runs for the chat prompt (19.49 against 14.29). The difference between the two
methods: in the serve runs the chat prompt follows a 256-token code answer; in the recordings it follows a
64-token warm-up. Which experts are cached when the chat prompt starts is different, and the prefetch's gain
depends on that. Not explained further in this run.

Videos (not in the repository): `take1-llamacpp-vs-cluaiz.mp4`, `take2-llamacpp-vs-cluaiz.mp4`, made from the
`.cast` files with `agg` and `ffmpeg` (`demo/`).

## 4. Screen recordings of the serve test itself (four prompts)

Section 3 recorded a different sequence (a short warm-up, then one prompt), so it did not show what section 1
measures. `demo_record.sh` with `SEQ=1` records the serve test itself: one load, then code, chat, list and long
in order with their own `max_tokens`, no warm-up, streamed by `stream_seq.py`. Two takes each, order L, C, C, L.

The L4 VM of sections 1-3 was out of capacity, so this ran on the other `g2-standard-8` (`cluaiz-32gb`, same
type, NVMe boot disk, Debian 13, kernel 6.12.118), same release, same llama.cpp tag (`b12925`, built there), same
model file size, same limits. The planner made the same plan there (`demo-4-prompts/vm2-plans.txt`).

First try (`demo-4-prompts-first-try/`): Cluaiz's first answer waited 121 s, because the test home's registry
copied from an old home pointed `local_dir` to another copy of the same model: `models.load` loaded one path and
the first chat request unloaded it and loaded the other (`d1_C.server.log`, "Model unloaded", then a second
"Loading model"). A test setup fault; the registry was fixed and all four takes recorded again.

Second try (`demo-4-prompts/`), no reload in either Cluaiz take (no "Model unloaded" line):

| Prompt | llama.cpp take 1 / 2 (first token, t/s) | Cluaiz take 1 / 2 (first token, t/s) | t/s ratio (take 1) |
|---|---|---|---|
| code | 28.0 s, 4.41 / 28.0 s, 4.40 | 19.1 s, 5.84 / 19.0 s, 5.85 | 1.32x |
| chat | 13.4 s, 20.60 / 13.2 s, 20.77 | 10.1 s, 29.14 / 10.1 s, 29.15 | 1.41x |
| list | 10.5 s, 9.09 / 10.3 s, 9.07 | 7.2 s, 10.61 / 7.2 s, 10.63 | 1.17x |
| long | 33.7 s, 13.32 / 33.8 s, 13.47 | 35.1 s, 17.32 / 34.8 s, 17.59 | 1.30x |

Load: llama-server 109 s, cluaiz serve 129-130 s (`loads.txt`). The whole four-prompt sequence ends after about
134 s for Cluaiz and 165 s for llama.cpp (video lengths). Take 1 is in the repository as a greyscale GIF
(4 fps): `test/benchmarks/assets/ssd-streaming-moe/run89-llamacpp-vs-cluaiz-4-prompts.gif`. The MP4 files
(`take1-llamacpp-vs-cluaiz-4-prompts.mp4`, `take2-...`) are not in the repository.

## 5. Laptop: the same four-prompt recording on Windows (2026-12-03)

Machine: the owner's laptop, RTX 3050 A Laptop 4 GB (906 MiB already used), 23.7 GB RAM (10.9 GB free at the
start), Micron NVMe SSD, Ryzen 7 7435HS, Windows 11, used for other work during the run (no memory cap, no page
cache drop). Model: MiniCPM-V 4.7 35B-A3B Q6_K, 28,513,556,640 bytes (larger than RAM). Cluaiz 0.2.0 release
(win-x64 + llama-cuda12 + cudart12, SHA256 checked) in an isolated home on port 8011; llama.cpp b12925
`win-cuda-12.4-x64` on port 8091. Script: `laptop/lap_record.py`.

Cluaiz's plan here: `n_gpu_layers = -1, n_cpu_moe = 40, n_ctx 16384, KV q8_0`, **no MoE cache and no prefetch**
(no "MoE cache size" or "Expert prefetch" line). llama-server got the same placement and KV type.

| Prompt | llama.cpp take 1 / 2 (first token, t/s) | Cluaiz take 1 / 2 (first token, t/s) |
|---|---|---|
| code | 13.9 s, 4.28 / 10.3 s, 4.19 | 46.5 s, 2.85 / 96.4 s, 3.75 |
| chat | 8.2 s, 9.95 / 7.5 s, 9.63 | 23.1 s, 9.20 / 18.3 s, 9.43 |
| list | 6.3 s, 4.04 / 4.5 s, 7.01 | 19.4 s, 5.16 / 12.8 s, 6.79 |
| long | 129.0 s, 7.57 / 69.5 s, 6.25 | 116.4 s, 5.43 / 105.2 s, 7.09 |

On this laptop Cluaiz is not faster: generation is about the same or lower, and the first token is much later.

**Bug found:** after CEP `models.load`, the first chat request unloads the model and loads it again (one "Model
unloaded" line in each Cluaiz take). `models.load` opened `\?\C:\...\MiniCPM-V-4_7-35B-A3B-Q6_K.gguf` and the chat
request `C:\...\MiniCPM-V-4_7-35B-A3B-Q6_K.gguf`: the same file under two spellings is treated as a different model
(`laptop/d1_C.server.log` lines 54, 343, 384). The reload (preflight "model load 36566 ms") is inside the code
prompt's first token. The first VM try of section 4 is likely the same fault (two paths for one model). Not fixed.

Prompt processing is also slower in Cluaiz here (chat prompt, 32 tokens: 22.0 s vs 8.0 s in llama-server, take 1),
not explained in this run. The laptop was in use, so the takes vary (llama.cpp list 4.04 vs 7.01 t/s).

## Answer

- Real test, one load, the four prompts in order: the released Engine 0.2.0 with its defaults generates
  **1.15-1.64x faster than llama.cpp with the same placement and MoE cache**, and 1.41-2.23x faster than
  llama.cpp's defaults, on Qwen3-30B-A3B Q4_K_M (18.6 GB) with 8 GB VRAM free and 12 GB RAM.
- Unlike run 48, Cluaiz with the prefetch off is not equal to llama.cpp here (1.00-1.18x): something besides the
  prefetch helps on this model; not found in this run.
- Prompt speed: pp512 0.89x of llama.cpp with the cache.
- Recording of the serve test itself (section 4, second VM): Cluaiz generates 1.17-1.41x faster on all four
  prompts and starts the first three earlier; the long prompt starts 1.4 s later.
- In the side-by-side recordings (short warm-up, then one answer) Cluaiz starts and finishes first but its
  token rate is lower (0.83-0.94x). A post that shows this video must not claim faster generation from it.

## Not proven / open

- Windows: `models.load` then chat reloads the model (path spelling), and slower prompt processing (section 5).

- Why the recordings and the serve runs disagree on the chat prompt (cache state after different warm-ups).
- Why Cluaiz with the prefetch off is faster than llama.cpp with the same cache on this model.
- Disk read per run: the script read `/proc/diskstats` for the device `root`, which does not exist there, so every
  "read 0 MiB from disk" in `results/*.delta` is wrong. Major faults are counted.
- The `pkill` of `cluaiz serve` by the script user failed ("Operation not permitted") in `C-serve` runs; each run
  still ended (rc 0) and no server was left after the run (checked with `ps`).
- One machine, one model, a balanced persistent disk; NVMe desktops and Windows are not tested here.
