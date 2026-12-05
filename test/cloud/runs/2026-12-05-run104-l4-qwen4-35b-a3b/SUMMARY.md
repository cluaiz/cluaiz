# Run 104 (2026-12-05): Qwen4-35B-A3B (unsloth GGUF) on the released Engine 0.2.0, L4 VM

## Question

How fast does `unsloth/Qwen4-35B-A3B-GGUF` run on the released Engine 0.2.0: full GPU on a 24 GB card, and
SSD streaming with 8 GB of VRAM and 12 GB of RAM (the run 89 method)?

## Answer

It does not load. The llama.cpp inside Engine 0.2.0 stops at the tokenizer:

```
llama_model_load: error loading model: error loading model vocabulary: unknown pre-tokenizer type: 'qwen4'
```

(`results/probe_bench.log`). The Engine then tried CPU only and a load without mmap; both stop at the same line,
and `cluaiz bench` ends with "this is not a lack of memory, so no smaller placement was tried". No speed number
exists for this model on 0.2.0, so none of the planned speed tests (full GPU, four prompts, `cluaiz bench`,
context sizes, thinking, tools, SSD streaming, CPU only) ran.

## Why

- The GGUF files say `general.architecture = qwen4exp`. The Engine's llama.cpp fork (submodule
  `engine/llama/llama.cpp` at `96b0cfb2d`, 2026-11-24; the same commit in tag `v0.2.0` and in `main` today) already
  knows the architecture (`src/llama-arch.cpp:49`, `src/models/qwen4exp.cpp`), so `cluaiz show` reads the file.
- The model's tokenizer type `qwen4` is missing: `src/llama-vocab.cpp:2576-2583` accepts `qwen2` ... `qwen35`,
  not `qwen4`.
- Upstream adds it in ggml-org/llama.cpp PR #33626 "model: qwen4" (merged 2026-12-03, merge commit `74e7f44`,
  first release tag `b12969`). That PR changes `src/llama-vocab.cpp` (+5), `src/models/qwen4exp.cpp` (+19 -2),
  adds the chat template `models/templates/Qwen4-35B-A3B.jinja`, changes the tool-call parser
  `common/parsers/qwen3-coder.cpp` and `tools/server/server-common.cpp`. A build of `main` fails the same way
  (same submodule commit), so no source build was made. Support needs the fork updated with PR #33626.
- The model card also names llama.cpp `--ple` (PR #31185) for loading the n-gram table from another file; not
  needed for the files as published.

## What `cluaiz show` reports (`results/probe_show.txt`)

UD-IQ2_XXS file 1: MoE (qwen4exp), 256 experts, 8 active, 41 blocks, context max 1,048,576, tools and thinking
(`<think> ... </think>`). Plan: full GPU, 11.66 GB of 21.08 GB usable VRAM at 16,384 tokens of F16 KV.

Planner finding: it counts only file 1 (11.88 GB). Every quant of this model is two files, and file 2 (11.52 GB
for UD-IQ1_S up to UD-Q4_K_XL) holds only the per-layer n-gram table `per_layer_token_embd.weight` (model card,
`engram/README.md`). That table is missing from the plan's memory numbers. Once the tokenizer is supported, check
that the plan counts file 2 (the model card keeps the table in system RAM with `-ot per_layer_token_embd=CPU`).

## Setup

| Item | Value |
|---|---|
| Machine | GCP `cluaiz-32gb`, `g2-standard-8`, us-central1-c: NVIDIA L4 23,034 MiB (driver 620.70.06), 8 vCPU, 32 GB RAM, NVMe persistent disk, Debian 13, kernel 6.12.118 (`results/machine.txt`) |
| Disk | grown from 150 to 230 GB for the downloads (6.5 GB was free) |
| Cluaiz | release v0.2.0 linux-x64 + llama-cuda12 + cudart12 in `~/r89/cz`: the files whose SHA256 run 89 checked against the release's `SHA256SUMS.txt`; `cluaiz 0.2.0 (alpha)`. The tarballs were deleted after run 89, so the check was not repeated |
| Home | isolated `CLUAIZ_HOME=~/r104/home-probe`, `CLUAIZ_PORT=8011` |
| Model files | UD-IQ2_XXS 11,876,524,128 + 11,520,258,240 bytes; UD-IQ4_XS 20,516,282,464 + 11,520,258,240 bytes (`results/download.log`, `scripts/dl104.sh`); kept on the VM disk in `~/r104/models/` |

## Quants in the repository (Hugging Face API, GB = 10^9 bytes, file 1 + file 2)

UD-IQ1_S 9.75 + 11.52; UD-IQ1_M 10.83 + 11.52; UD-IQ2_XXS 11.88 + 11.52; UD-IQ2_XS 12.95 + 11.52; UD-IQ2_S
14.02 + 11.52; UD-IQ2_M 15.09 + 11.52; UD-Q2_K_XL 16.16 + 11.52; UD-IQ3_XXS 17.21 + 11.52; UD-IQ3_S 18.29 + 11.52;
UD-Q3_K_XL 19.36 + 11.52; UD-IQ4_XS 20.52 + 11.52; UD-IQ4_NL 21.58 + 11.52; UD-Q4_K_S 22.66 + 11.52; UD-Q4_K_M
23.66 + 11.52; UD-Q4_K_XL 24.72 + 11.52; UD-Q5_K_S 25.90 + 15.36; UD-Q5_K_M 27.02 + 15.36; UD-Q5_K_XL 27.84 +
15.36; UD-Q6_K 29.19 + 21.76; UD-Q6_K_XL 30.45 + 21.76; UD-Q8_K_XL 40.53 + 21.76; Q8_0 38.23 + 21.76; BF16 three
files, 112.81 in all. Also `MTP/mtp-Qwen4-35B-A3B-Q8_0.gguf` 2.01, mmproj BF16/F16 0.90, F32 1.79, and the
`engram/` tables (IQ4_NL 11.52, Q5_1 15.36, Q8_0 21.76, BF16 40.96).

## Rerun

On the VM: `bash scripts/dl104.sh`, then
`CLUAIZ_HOME=~/r104/home-probe CLUAIZ_PORT=8011 CLUAIZ_NONINTERACTIVE=1 ~/r89/cz/cluaiz bench <file 1> -p 512 -n 128 -r 1 -v`.

## Pending

| Item | Needs |
|---|---|
| All speed tests (full GPU, four prompts, bench, 4k/16k/32k, thinking, tools, SSD streaming, CPU only) | the fork updated with ggml-org/llama.cpp PR #33626, then an Engine build or release |
| Planner counting file 2 (n-gram table) | a check once the model loads |
| App screen recording | a model that loads |
