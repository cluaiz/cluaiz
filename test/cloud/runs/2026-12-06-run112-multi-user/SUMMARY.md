# Run 112 (2026-12-06): many users on one loaded model (`serving.slots`), CPU

Google Cloud Spot VM `cluaiz-mu-cpu`: `e2-standard-4` (4 vCPU, 16 GB), Ubuntu 24.04, no GPU. Release builds
made on the VM with `cargo build -p cmd --release --no-default-features` (CPU only, 17 min): the new build is
branch `feat/multi-user` at f3067911 (shared steps, `raw/commit.txt`), the old build is its base 94b70f17
(`raw/build_base.log`). Isolated home `~/r112/homes/models`, port 8011. Model: `unsloth/Qwen3-0.6B-GGUF:Q4_K_M`
(`raw/pull.out`); Qwen3-1.7B Q4_K_M is the second model of the model-switch check. Driver: `scripts/run112.sh`;
the whole sequence is in `raw/pipeline.log`.

## Answers

1. **One user is as fast as before.** Old and new build alternating, 3 rounds of 6 requests (256 tokens):
   generation 42.47 t/s old, 42.10 t/s new, 42.19 t/s new with 4 slots (a lone user on the shared-step path);
   prompt 134-136 t/s for all three (`raw/speed.out`). The spread inside one build (41.9-43.2) is larger than
   the difference.
2. **Outputs at one slot are the same.** Run 109's 14 golden cases (thinking, tools, JSON schema, stop strings,
   image, saved KV across a restart, MTP, history drop, context shift): old against new ALL SAME, old twice ALL
   SAME, new twice ALL SAME (`raw/compare_*.out`).
3. **Many users: the total rises and the first token comes much sooner.** 1 / 4 / 10 / 50 / 100 users at once,
   3 rounds each, max_tokens 128, medians of the rounds (`raw/ladder_slots1.out`, `raw/ladder_slots32.out`):

   | Users | One slot (as before): total t/s | first token p50 / p95 | 32 slots of 1,024 tokens: total t/s | per user t/s | first token p50 / p95 | Errors |
   |---|---|---|---|---|---|---|
   | 1 | 37.2 | 0.15 / 0.15 s | 36.9 | 38.5 | 0.15 / 0.15 s | 0 / 0 |
   | 4 | 36.0 | 4.4 / 6.7 s | 47.6 | 15.4 | 0.62 / 0.80 s | 0 / 0 |
   | 10 | 36.2 | 7.3 / 18.6 s | 42.9 | 4.9 | 1.07 / 2.52 s | 0 / 0 |
   | 50 | 35.4 | 55.8 / 108.1 s | 43.5 | 1.6 | 10.3 / 63.1 s | 0 / 0 |
   | 100 | 36.0 | 106.9 / 202.5 s | 42.6 | 1.5 | 62.3 / 138.6 s | 0 / 0 |

   With one slot the users wait in line: the total stays at 36 t/s and the first token waits for everyone ahead.
   With 32 slots up to 32 users answer at once: the total is 18-32% higher, and the first token comes 4 to 7
   times sooner up to 10 users. On 4 CPU cores the decode is limited by compute, so the gain is small next to
   what a GPU gives; that is the next run (L4).
4. **Edge cases: 5 of 5 PASS** (`raw/edge.out`, 8 slots, `max_queued` 4): 3 clients that closed their stream
   after 5 pieces freed their slots and 6 new requests answered right after; a 28,906-token prompt got HTTP 400
   `exceed_context_size_error` while 3 requests at the same time answered; of 16 requests sent together 12
   answered and 4 got HTTP 429 `busy`; 8 equal prompts all answered; a request for another model while 4 ran
   loaded it and answered, and no request got "No model loaded".
5. **Soak, 30 minutes, 16 users, 8 slots of 1,024 tokens** (`raw/soak.out`): 240 requests done, 37 errors, all
   `request (1161 tokens) exceeds the available context size (1024 tokens)`. Resident memory 1,627 MB at the
   start and 1,399 MB at the end (no growth). The errors come from the test setting, not the slot path: the
   soak's longest questions are about 1,108-1,161 tokens, longer than a slot. The same question on one slot with
   a 1,024-token context (`custom_context_window`) gives the same HTTP 400 (`raw/out2/ctxcheck.out`): a single
   message longer than the context cannot be fitted by dropping older turns (there are none), on either path,
   as llama-server answers `exceed_context_size_error`. With 8 slots of 2,048 tokens the same question answers
   (prompt 1,108 tokens).

## Follow-up: soak with slots of 2,048 tokens

`scripts/ctxcheck.sh`, 16 users, 8 slots of 2,048 tokens, 10 minutes (`~/r112/out2/soak2048.out` on the VM):
not finished when this summary was written; at minute 1.5: 5 requests done, 0 errors, resident memory 2,519 MB.
Its result is to be copied into `raw/out2/` from the VM disk.

## Not done

- The same ladder on the L4 GPU: the project's GPU quota is 1 and another VM held it during this run.
- Prompts are processed in their own decodes while the other slots wait (llama-server mixes prompt chunks into
  the step's batch); it shows in the first-token times at 50 and 100 users.
