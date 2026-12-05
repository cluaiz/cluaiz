# Run 105 (2026-12-05): chat load baseline (plan P0) and the admission queue

Google Cloud Spot VMs, release builds, isolated `CLUAIZ_HOME`, port 8011. Chat models pulled with
`cluaiz pull`: `unsloth/Qwen3-0.6B-GGUF:Q4_K_M`, `unsloth/Qwen3-4B-GGUF:Q4_K_M`. Load tool:
`scripts/baseline_load.py` (streaming chat, `max_tokens` 128, temperature 0; time to first token,
decode tokens per second per request, total tokens per second). Rounds per level as in each file.

## Baseline: commit 4f6f6b3f (before the admission queue)

L4 GPU (`g2-standard-8`, CUDA build), `raw/baseline_q06b_gpu.out`, `raw/baseline_q4b_gpu.out`:

| Model | Users | First token p50 / p95 | Per request tokens/s | Total tokens/s | Errors |
|---|---|---|---|---|---|
| Qwen3-0.6B Q4_K_M | 1 | 0.035 / 0.036 s | 312.7 | 304.3 | 0 |
| Qwen3-0.6B Q4_K_M | 4 | 1.83 / 3.42 s | 306.1 | 302.1 | 0 |
| Qwen3-0.6B Q4_K_M | 10 | 5.27 / 9.57 s | 306.6 | 303.1 | 0 |
| Qwen3-4B Q4_K_M | 1 | 0.056 / 0.056 s | 80.5 | 79.7 | 0 |
| Qwen3-4B Q4_K_M | 4 | 13.5 / 23.4 s | 79.3 | 79.0 | 0 |
| Qwen3-4B Q4_K_M | 10 | 31.4 / 71.8 s | 79.4 | 78.8 | 0 |

What it shows: the Engine generates one request at a time. Total tokens per second stays the same
from 1 to 10 users and the first token waits for the requests ahead. Several users at once on one
loaded model (continuous batching, plan P4) is the change that would raise the total.

## Admission queue (the working tree on top of 4f6f6b3f, committed after this run)

`scripts/admission_e2e.py` on the `e2-standard-8` CPU VM, Qwen3-0.6B: 5 checks, 0 failed
(`raw/admission.out`):

- `serving.max_queued: 3`: of 6 requests sent together, 4 answered and 2 got HTTP 429 `busy` at once
  (0.0 s) with `Retry-After: 60`.
- `queue_timeout_seconds: 2`: a request behind a long answer got `busy` after 2.0 s.
- User alice (her own organisation) queued 5 turns, then bob 1: finish order a0, b, a1, a2, a3, a4.
- `auth.max_api_keys: 3`: the 4th key was refused (`token_limit`).

`/metrics` and `/health` on the same build (`raw/metrics_check.out`): 404 while `ops.metrics_enabled`
is off; after `config.set` section `ops`, 200 with `text/plain; version=0.0.4`; `/health` shows
`chat_queued` and `embedding_queue`.

Same build, load (`raw/baseline_q06b_cpu8.out`, CPU 8 vCPU): 1, 4, 10 users with 0 errors; total
61.9, 61.1, 59.8 tokens/s (the queue adds no measurable cost).

The first try on the L4 (`raw/gpu_first_admission_try.out`) failed two checks: the 0.6B model answered
faster than the test sent requests, so the queue never filled (the test now sends them together, with
longer answers); and bob finished fourth because a new organisation was queued behind the running
one. The admission code was changed so an organisation that starts waiting goes ahead of the
organisation holding the model (unit test `another_org_goes_next_even_behind_many_turns`), and the
CPU run above is of that code. On the same L4 try, 50 users at once gave 66 of 100 `busy`: all
requests had the same organisation and `per_org_max_queued` is 16, as set.

## Rerun

```bash
bash scripts/run105.sh pull
LEVELS=1,4,10 ROUNDS=3 bash scripts/run105.sh baseline qwen3-0.6b-gguf-Q4_K_M q06b
bash scripts/run105.sh admission qwen3-0.6b-gguf-Q4_K_M
```
