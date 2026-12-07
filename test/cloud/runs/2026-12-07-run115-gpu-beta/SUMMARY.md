# Run 115 (2026-12-07): shared steps (`serving.slots`) on the L4 GPU, checks for 0.3.0 beta

Google Cloud `cluaiz-32gb`: `g2-standard-8` (8 vCPU, 32 GB RAM), NVIDIA L4 23,034 MiB, driver 620.70.06
(`results/machine.txt`). Built on the VM from local `main` at 5a527a24, llama.cpp fork 066fed9d2
(`results/commit.txt`), `cargo build -p cmd --release` with CUDA, 6 min 02 s incremental (`results/build.log`).
Isolated home `~/r115/home`, port 8011, `n_gpu_layers` -1. Models (`results/pull.out`): Qwen3-0.6B Q4_K_M (run 112's
model), Qwen3-1.7B Q4_K_M (model switch), Qwen3.5-0.8B and Qwen3.5-2B-MTP Q4_K_M, bge-small-en-v1.5 (embeddings);
MoE Qwen4-35B-A3B UD-IQ2_XXS (run 107's files). Driver `scripts/run115.sh`, sequence `scripts/pipeline115.sh`, log
`results/pipeline.log`. The full ladder tables (all 15 configs x 8 user levels) are printed by
`python3 scripts/summ115.py results`.

## Results per item

| # | Item | Result | Numbers | Raw |
|---|---|---|---|---|
| 1 | Ladder, Qwen3-0.6B | PASS | 15 configs x 8 levels x 2 rounds, 0 errors in 6,180 requests | `ladder_q3_*.out` |
| 1 | Ladder, Qwen4-35B-A3B (MTP on, default) | FAIL (bug 1) | 0 errors in 3,090 requests, but 59-64 t/s total at every level and slot count | `ladder_q4_*.out` |
| 1 | Same MoE, `CLUAIZ_MTP=off` | PASS | 116 t/s at 8 users; first token p50 3.3 s at 32 users on 32 slots | `ladder_q4mtpoff_*.out` |
| 2 | Tool calls, single | PASS | Qwen4 20/20, Qwen3.5-2B 20/20, Qwen3.5-0.8B 18/20 (the model asked for the city) | `tools.out`, `tools.json` |
| 2 | Tool calls, multi-turn | PASS | 10/10 per model | `tools.out` |
| 2 | Parallel tool calls | FAIL (bug 4) | 0/60 had two calls | `tools.out` |
| 3 | Edge cases, slots > 1 | 9 PASS, 1 FAIL (bug 2) | section 3 | `edge*.out` |
| 4 | Soak 45 min, 16 users mixed | FAIL at the default fd limit (bug 3); PASS with the limit raised to 65,536 | section 4 | `soak_*` |
| 5 | Golden, greedy slots 1 vs 8 | same one at a time; differs when requests share steps | section 5 | `golden.out` |

## 1. Ladder

Streaming, max_tokens 128, temperature 0, one question per user (run 112's `multi_load.py`).

Qwen3-0.6B (medians of 2 rounds): one user 283-291 t/s total at every slot count. The best total is 435-460 t/s at
4-8 users (1.6x one user); at 16-100 users it is 330-380 t/s whatever the slot count. Slots cut the first-token wait:
32 users p50 4.6 s with 1 slot, 0.7-0.8 s with 32 slots. `ctx_per_slot` changes VRAM only: at 32 slots 4,490 /
8,076 / 15,246 MiB for 1,024 / 2,048 / 4,096.

Qwen4-35B-A3B, MTP on: all 45 cells 59-64 t/s total, first token p50 30-31 s at 32 users and 96-99 s at 100 users,
0 errors; VRAM 12,130-17,974 MiB. `server_ladder_q4_s8_c2048.log` has 327 `[MTP]` lines and no `[Batch]` line: every
request ran alone (bug 1).

Same MoE with `CLUAIZ_MTP=off`, ctx 2,048 (total / per user / first token p50-p95 s / errors):

| users | slots 8 | slots 32 |
|---|---|---|
| 1 | 66 / 68 / 0.06-0.06 / 0 | 66 / 68 / 0.06-0.06 / 0 |
| 8 | 116 / 16 / 0.71-1.17 / 0 | 116 / 16 / 0.69-1.15 / 0 |
| 32 | 80 / 11 / 20.43-37.30 / 0 | 111 / 4 / 3.25-7.08 / 0 |
| 100 | 75 / 9 / 73.62-144.87 / 0 | 84 / 3 / 47.76-101.62 / 0 |

456 `[Batch]` lines in the slots 8 log: the requests share the steps.

## 2. Tool calls (`scripts/tools115.py`, slots 4 x 4,096)

5 requests per case (seeds 1-5, temperature 0.7). Pass: a structured `tool_calls` entry with a JSON `city`.
Single calls across stream off/on x think off/on: Qwen4 20/20, Qwen3.5-2B 20/20, Qwen3.5-0.8B 18/20 (two answers
asked for the city name, finish `stop`). Multi-turn with the tool result sent back: 5/5 stream off and 5/5 on, per
model. Parallel (two cities, `parallel_tool_calls` absent or true, stream off/on): 0/5 in all 12 cases; every answer
has one call (bug 4).

## 3. Edge cases

| Check | Setting | Result |
|---|---|---|
| Prompt of 28,906 tokens while 3 others run | slots 8 x 1,024 | PASS: HTTP 400 `exceed_context_size_error`, others answer |
| Cancel mid-stream (3 clients) | slots 8 | PASS: 6 new requests answer after |
| Disconnect before the first token (4 sockets) | slots 8, max_queued 4 | PASS: 12/12 answer |
| 429 busy (18 at once) | slots 8, max_queued 4 | PASS: 6 x 429 `busy`, `Retry-After: 60`; 12 answer |
| Full queue (16 at once) | slots 8, max_queued 4 | PASS: 12 answer, 4 x 429 |
| Same prompt x8 | slots 8 | PASS (4 different texts at temperature 0, section 5) |
| Image request while 3 text turns run | slots 4, Qwen3.5-0.8B | PASS: "red", text turns finish |
| MTP request alone, then 5 at once | slots 4, Qwen3.5-2B-MTP | PASS: all answer, one after the other |
| Switch to Qwen3-1.7B while 4 users run | slots 8 | PASS |
| Switch to the split MoE while 4 users run | slots 8 | FAIL in 2 of 4: HTTP 500 "GGUF has no general.architecture: ...00002-of-00002.gguf" (bug 2) |

## 4. Soak (`scripts/soak115.py`, 16 users, slots 8 x 4,096)

1. Mixed (chat, tools, embeddings), default open-file limit 1,024: 0 errors for 10.5 minutes, then "not installed" /
   "not found" errors; 696 `Too many open files (os error 24)` lines; 966 of 1,017 descriptors were eventfds.
2. Chat and tools only: eventfds 6 to 970 in 10 minutes, then every request failed; 3,169 such lines.
3. Mixed, 45 minutes with `ulimit -n 65536`: 955 chats, 2,715 tool calls (all structured), 828,620 embeddings,
   0 errors, 0 panics; RSS 939-993 MB, VRAM 4,554-4,564 MiB; eventfds 6 to 3,599.

Leak isolation (`fd2.out`, `fd3_s*.out`, `fd4.out`): +50 eventfds per 50 chat or tool requests in every variant, at
slots 1 and 8, from Python and curl. 6,000 embedding requests left the count at 11-15. One run where 200 curl chats
added only 4 is not explained (`fdrepro.out`).

## 5. Golden outputs (`scripts/golden115.py`)

8 prompts, temperature 0, seed 42, max_tokens 200, think off; reference: slots 1, one at a time.

| Model | slots 1 again | slots 8, one at a time | slots 8, all 8 at once |
|---|---|---|---|
| Qwen3-0.6B | 8/8 same | 8/8 same | 5/8 same |
| Qwen4-35B-A3B, MTP on | 8/8 same | 8/8 same | 8/8 same (ran one by one, bug 1) |
| Qwen4-35B-A3B, MTP off | 8/8 same | 8/8 same | 4/8 same |

When requests share a step the kernels run with another batch size, so greedy text can change (after 24-415
characters here). Not compared with llama-server `--parallel` in this run.

## Bugs found (not fixed in this run)

1. **MTP model: `serving.slots` > 1 never shares steps.** `engine/runtime/src/host.rs:892`
   `mtp_alone = self.mtp && self.batch.idle()`: a request running alone is not in the shared queue, so the next one
   sees it idle too. The comment at host.rs:887-890 says it shares the steps when others are present.
2. **Model registry read during a write is taken as broken and rebuilt, losing saved fields** (`huggingface_repo`,
   quantization, the split MoE's main file). `results/server_edge_switch_moe.log:144-148`, `results/registry_evidence/`.
   Breaks the rule that saved model fields are never silently replaced.
3. **One eventfd stays open per chat or tool request**; at the default 1,024 limit the Engine stops answering after
   about 1,000 requests and reads `permission.json` as missing (defaults while running).
4. **Parallel tool calls never returned:** `engine/llama/src/ffi/chat_bridge.cpp:60-61` sets
   `inputs.parallel_tool_calls = false` and ignores the request's value.

## Open

- Qwen3-0.6B total stays at 330-460 t/s with 8-32 slots; GPU use during the ladder was not sampled.
- The run where 200 curl chats added only 4 eventfds.
- Golden differences under shared steps not compared with llama-server `--parallel`.

## How to rerun

On a GPU VM with the source built (`cargo build -p cmd --release`): copy `scripts/` to `~/r115/scripts`, pull the
models in `results/pull.out`, `bash run115.sh reg` for the MoE, then
`STEPS="tools edge golden ladq3 ladq4" bash pipeline115.sh`; follow-ups `switch edgefix switchmoe fd2 fd3 fd4 fdrepro
soakct soakhi mtpoff goldenmtpoff`. Tables: `python3 summ115.py results`.
