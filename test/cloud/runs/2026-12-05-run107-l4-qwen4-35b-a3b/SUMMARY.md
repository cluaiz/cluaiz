# Run 107 (2026-12-05): Qwen4-35B-A3B on the Engine with llama.cpp b13004, L4 VM, full GPU and SSD streaming

## Question

1. Does `unsloth/Qwen4-35B-A3B-GGUF` run on the Engine, and how fast: full GPU on a 24 GB card, and with SSD
   streaming at 8 GB of VRAM and 12 GB of RAM (run 89's limits)?
2. After the fork sync to upstream llama.cpp `b13004` (needed for Qwen4), do our own features still work and is
   run 89's case as fast as before?

## Answer

- The released Engine 0.2.0 cannot load the model: its llama.cpp has no `qwen4` tokenizer
  (`results/release-0.2.0-probe/probe_bench.log`, "unknown pre-tokenizer type: 'qwen4'"). The fork was merged with
  upstream `b13004` (597 commits, no conflicts, `fork-sync-notes.md`); with it the model loads.
- Full GPU, UD-IQ2_XXS (23.4 GB of files): `cluaiz serve` generates 65-96 t/s (MTP on, the default), 65-67 t/s
  with MTP off; first token 0.13-0.25 s on short prompts. `cluaiz bench` tg128 67.9 t/s.
- UD-IQ4_XS (32.0 GB of files) also runs full GPU on the L4 (19.65 GB of VRAM, the 11.05 GB n-gram table in RAM):
  64-88 t/s in `cluaiz serve`, first token 0.15-0.26 s on short prompts, `cluaiz bench` tg128 61.5 t/s.
- SSD streaming, UD-IQ4_XS with 8 GB of VRAM free and 12 GB of RAM: 9.8-26.7 t/s on the four prompts, `cluaiz
  bench` tg128 25.0 t/s, tg400 39.2 t/s. Each serve round reads about 50 GB from the disk.
- Run 89's case with this build: same plan, MoE cache and prefetch active; the released 0.2.0 binary on the same VM
  is within 3% on most numbers, 5% faster on the long prompt's generation and 12% faster on the pp512 prompt in
  serve (section 5).
- Client tool calls: Qwen3-30B-A3B returns the call; Qwen4 does not (the Engine does not read the model's call;
  section 4). Not fixed in this run.

## Setup

| Item | Value |
|---|---|
| Machine | GCP `cluaiz-32gb`, `g2-standard-8`, us-central1-c: NVIDIA L4 23,034 MiB (driver 620.70.06, power limit 72 W), 8 vCPU (Xeon 2.20 GHz, 4 cores / 8 threads), 32 GB RAM, balanced persistent disk on NVMe (230 GB), Debian 13, kernel 6.12.118 (`results/machine.txt`) |
| Engine | `main` at `a1041d66` plus the chat bridge change of `d4d6542a`, built on the VM with `cargo build -p cmd --release` (`results/build.log` steps in `scripts/build.sh`); fork `066fed9d2` (upstream `b13004` merged into `cluaiz-main`) |
| Released binary (A/B) | `cluaiz-0.2.0-linux-x64` + `-llama-cuda12` + `-cudart12`, the files run 89 checked by SHA256 |
| Model | `unsloth/Qwen4-35B-A3B-GGUF`: UD-IQ2_XXS 11,876,524,128 + 11,520,258,240 bytes, UD-IQ4_XS 20,516,282,464 + 11,520,258,240 bytes (file 2 of every quant is the n-gram table `per_layer_token_embd.weight`) |
| Homes | isolated `CLUAIZ_HOME` per run under `~/r104/`, port 8011; registry entries written from the GGUF header by `scripts/register.py` |
| Prompts | `cmd/src/cli/data/bench_mtp_prompts.json` (code, chat, list, long), greedy, then pp512 and pp2048 prompts (`scripts/client107.py`, the same text as run 89's `fair_client.py`) |
| Limits (SSD, regression) | run 89's `run_case_g.sh` unchanged: `vram_hog.py 0 8` (8 GB of VRAM left), every run in a 12 GB `MemoryMax` cgroup with no swap, page cache dropped before every run, 4 threads, `CLUAIZ_MTP=off` |
| Power | `nvidia-smi` once a second for the whole run (`results/out/power.csv`) |
| Rounds | 3 (median, range in brackets) unless noted |

## 1. Plans (`cluaiz show`, `results/out/show_*.txt`)

| Quant | Plan on the free L4 | GPU | RAM |
|---|---|---|---|
| UD-IQ2_XXS | full GPU, 16,384 tokens F16 KV | 11.66 GB (weights 10.78, KV 0.41, buffers 0.47) | input embeddings 11.00 GB |
| UD-IQ4_XS | full GPU, 16,384 tokens F16 KV | 19.65 GB (weights 18.77, KV 0.41, buffers 0.47) | input embeddings 11.05 GB |
| UD-IQ4_XS with 8 GB VRAM and a 12 GB cap | MoE split: experts of 41 layers in RAM, MoE cache 4,267 MiB in VRAM, 90% of the misses on the CPU, expert prefetch on | | |

The RAM line counts the n-gram table since the planner change `cff85662` (before it: 0.27 GB, file 1 only).

## 2. Full GPU, UD-IQ2_XXS

`cluaiz bench` (`results/out/full_bench.md`; the page cache was dropped before it): pp512 276.87, pp2048 284.98,
tg128 67.88 t/s. The same bench with the n-gram table already in the page cache (`sweep_ctx*.md`):

| Context | pp512 t/s | tg128 t/s |
|---|---|---|
| 4,096 | 1,601.73 ± 1,094.55 (first repetition read the table from disk) | 67.63 |
| 8,192 | 2,414.08 | 70.10 |
| 16,384 | 2,398.56 | 69.66 |
| 32,768 | 2,374.78 | 69.36 |

So prompt speed does not depend on the context size; it drops while the 11 GB table is read from the disk
(about the first minute after a cold start). Larger prompts at larger contexts (`full_ctx*.md`, one run each, cold):
pp2048 at 4k 2,442.65, pp8192 at 16k 437.29, pp16384 at 32k 327.77 t/s.

`cluaiz serve`, one load per round, page cache dropped, thinking off, MTP default (on), `results/out/full_serve_r*.off.*`:

| Prompt | Prompt tokens | Answer tokens | First token | Generation t/s |
|---|---|---|---|---|
| code | 42 | 256 | 0.25 s | 80.68 (79.75-81.24) |
| chat | 44 | 145 | 0.14 s | 65.01 (64.66-65.67) |
| list | 45 | 180 | 0.14 s | 95.91 (95.38-98.02) |
| long | 815 | 128 | 1.16 s | 75.21 (75.04-75.95) |
| pp512 | 538 | 16 | 0.38 s | |
| pp2048 | 2,176 | 16 | 1.12 s | |

Load (CEP `models.load` to ready): 60.2 s every round, of which 56 s is `load_tensors` reading 23.4 GB from the
cold disk (about 420 MB/s, `full_serve_r2.server.log` 09:41:49 to 09:42:45).

MTP: the model has one NextN layer; the Engine drafts up to 3 tokens per step and accepted 30-62% of the guesses
(`[MTP]` lines). One round with `CLUAIZ_MTP=off` (`mtpoff.md`): code 65.60, chat 65.45, list 66.83, long 65.00 t/s.

Thinking on (`full_serve_r*.on.*`): code 705 tokens (448 reasoning), chat 709 (522 reasoning; 1,488 in one round),
list 288 (106), long 250 (121), first token 0.13-0.47 s, 66.8-86.6 t/s. `max_tokens` (256 / 128) limited the
answer, not the reasoning.

CPU only (`cpu.md`, 4,096 tokens, one run): pp512 31.89, tg128 6.97 t/s, peak RSS 12.8 GB.

## 3. Full GPU, UD-IQ4_XS

The planner puts all 41 blocks on the GPU (19.65 GB) and the n-gram table in RAM (11.05 GB). `cluaiz bench`
after one warm-up load (`full4_bench.md`): pp512 1,597.00 ± 1,196.72 (the first repetition read the table from
disk), pp2048 285.55, tg128 61.50 t/s; peak RSS 19.6 GB.

`cluaiz serve`, 3 rounds, page cache dropped, thinking off, MTP default (on) (`full4_serve_r*`):

| Prompt | Prompt tokens | Answer tokens | First token | Generation t/s |
|---|---|---|---|---|
| code | 42 | 244 | 0.26 s | 78.51 (78.29-78.67) |
| chat | 44 | 173 | 0.15 s | 64.14 (63.84-64.21) |
| list | 45 | 181 | 0.15 s | 88.04 (87.99-88.04) |
| long | 815 | 128 | 1.16 s | 68.78 (68.62-69.53) |
| pp512 | 538 | 16 | 0.38 s | |
| pp2048 | 2,176 | 16 | 1.08 s | |

Load: 102.3-103.3 s from a cold disk (32 GB of files).

## 4. Tool calls

Qwen3-30B-A3B (full GPU, same client, `tool3.*`): one call, `get_weather` with `{"city":"Paris"}`, llama.cpp's
parser read it (`[NativeTools] Parsed 1 call(s)`, grammar lazy with 1 trigger).

Qwen4 UD-IQ2_XXS (`full_serve_r*.off.jsonl`, prompt `tool`): the model wrote the call in its template's format
(`<tool_call><function=get_weather><parameter=city>Paris...`), but the Engine logged it as `plugin 'unknown'` with
the raw text, llama.cpp's parser returned 0 calls (grammar strict, 0 triggers), and the call waited for an
approval for 120 s, then the model answered that the call was denied. The template in the GGUF equals upstream's
`models/templates/Qwen4-35B-A3B.jinja`, whose tests parse such calls, so the difference is in the Engine's path;
not fixed here (the streaming code is being refactored in parallel).

## 5. Our features after the fork sync (run 89's case: Qwen3-30B-A3B Q4_K_M, 8 GB VRAM, 12 GB RAM)

Plan, MoE cache and prefetch as in run 89: `n_cpu_moe = 48`, `MoE cache size = 4544.65 MiB for 16740.00 MiB of host
experts, 80% of the misses on the CPU`, `llama_cluaiz_moe_prefetch: on, at most 4547 MiB per MoE cache upload`,
`first prefetch: 246 ranges` (`results/out/regress2/`).

| | code | chat | list | long | pp512 prompt | pp2048 prompt | bench pp512 | bench tg128 | bench tg400 |
|---|---|---|---|---|---|---|---|---|---|
| this build | 6.48 | 31.46 | 12.04 | 17.54 (17.38-17.66) | 20.68 (20.45-20.79) | 143.2 | 21.45 | 9.74 | 28.28 |
| release 0.2.0, same VM | 6.53 | 30.55 | 11.74 | 18.51 (18.31-18.97) | 23.44 (23.06-23.69) | 136.4 | 21.58 | 10.06 | 28.08 |
| run 89 recording on this VM (stream client, take 1) | 5.84 | 29.14 | 10.61 | 17.32 | | | | | |

The run 89 table of section 1 (`cluaiz-l4b`) has bench tg128 15.61; the release binary on this VM gives 10.06, so
that gap is the machine, not the build.

Also checked: a dense model loads (phi-4-mini Q4_K_M, pp512 6,265.19, tg128 91.56 t/s, `dense.md`).
Engine test suite (`cargo test --workspace --release`, `results/out/cargo_test2.log`): 1,037 passed, 2 failed
(`cluaiz-automation` `schema::tests::checks_the_common_keywords`, `cluaiz-builder` `media_assets` packaging; neither
touches llama.cpp or the planner); `cluaiz-models` 48 passed. One `cluaiz-api` test target (`artifact_acceptance`)
does not compile at this commit (PdfDocument / NativeAssets arguments), so `cluaiz-api` ran with `--lib` only (passed).

## 6. SSD streaming, UD-IQ4_XS, 8 GB VRAM, 12 GB RAM (`results/out/ssd2/`)

`cluaiz serve` defaults (MTP off by the script), page cache dropped before each round:

| Prompt | Prompt tokens | First token | Generation t/s | Prompt t/s |
|---|---|---|---|---|
| code | 42 | 13.96 s | 9.82 (9.78-9.82) | 3.04 |
| chat | 34 | 4.74 s | 26.67 (26.57-26.71) | 7.34 |
| list | 32 | 4.86 s | 22.58 (22.35-22.66) | 6.77 |
| long | 802 | 24.67 s | 24.13 (24.01-24.24) | 32.61 |
| pp512 | 525 | 20.06 s | | 26.28 |
| pp2048 | 2,163 | 21.17 s | | 102.6 |

`cluaiz bench`: pp512 97.47 (96.28-103.57), tg128 25.01 (24.96-25.55), tg400 39.18 (38.54-39.19) t/s. Disk read
per serve round 50.5-50.6 GB in 265 s; per bench round 34.0-34.4 GB in 180-182 s (`*.delta`).

## 7. GPU power (`power.csv`, by step of `steps.log`; median includes loading and idle gaps)

| Step | Median W | Max W |
|---|---|---|
| Qwen4 full GPU bench, contexts and serve | 28.6-40.9 | 72.5-75.0 |
| pp512 bench at 8k-32k context (GPU busy 82-99%) | 63.4-71.4 | 72.4-73.1 |
| Qwen4 SSD streaming | 32.4 | 71.7 |
| Qwen4 CPU only | 18.4 | 19.6 |

The L4's power limit is 72 W.

## 8. App screen recordings

The App (`cluaiz-app` web build, Vite on the local machine, headless Chromium 1208 through Playwright) talked to the
VM's `cluaiz serve` through an SSH tunnel on port 8011; requests to ports 8000 and 3000 were blocked in the browser
(7-10 blocked per take). Each take: a fresh Engine home with `optimization.think_mode Off`, the Midnight Blue theme
clicked in Settings > Theme, the model picked in the composer, then a coding prompt and a chat prompt
(`scripts/record.mjs`, `scripts/recengine.sh`).

| Take | Result |
|---|---|
| full GPU, UD-IQ2_XXS, take 1 | finished; the view stayed on the code answer during the chat answer (script fixed) |
| full GPU, take 2 | the model called the Engine's `remember` tool; the App showed "unknown wants to run" with the raw `<function=remember>` text and an approval card (the section 4 parse failure) |
| full GPU, take 3 | clean: code answer and chat answer; the App's bar showed 80-98 TPS, TTFT 2.0-2.7 s (the App's TTFT includes its own request preparation) |
| SSD, UD-IQ4_XS, 8 GB VRAM, 12 GB RAM, take 1 | the script sent the chat prompt while the first answer was still waiting (script fixed) |
| SSD, take 2 | the `remember` call and approval card again; not used |

With thinking on (the App's default effort Auto, an earlier dry run), the App showed Qwen4's reasoning with a
literal `</think>` in the answer and a chat title starting with `<think>`; over the API the reasoning came back
separated (`reasoning_content`, section 2).

## Rerun

Scripts in `scripts/`: `dl104.sh` (download), `build.sh` (checkout and build on the VM), `register.py`,
`client107.py`, `r107.sh` (show, dense, full, cpu), `r107b.sh` (ctx, tool3, mtpoff, regress, ssd), `r107c.sh`
(release A/B, tests), `r107d.sh` (UD-IQ4_XS full GPU), `summ107.py` (the tables above from `results/out/`).

## Pending

| Item | Why |
|---|---|
| Qwen4 client tool calls | the Engine does not read the model's call (section 4) |
| Long-prompt generation 5% and pp512-in-serve 12% below the release binary in run 89's case | not explained in this run |
| `llama_batch` API deprecated upstream | the Engine still uses it; compiles with warnings |
| UD-Q3/Q4_K quants, the 1M context | not measured |
| App recording with SSD streaming | blocked by the Qwen4 tool-call parse (section 8) |
| Qwen4 thinking shown raw in the App | `</think>` in the answer text on the App's path (section 8) |
