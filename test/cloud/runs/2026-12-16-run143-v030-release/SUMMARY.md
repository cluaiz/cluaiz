# Run 143 (2026-12-16): Cluaiz Engine v0.3.0 (beta) Release Verification (CPU + NVIDIA L4 GPU)

Release under test: GitHub tag `v0.3.0`, commit `84e730ce3a39371e92f2efb0f9f032234bee6384`.
Official Linux release binary SHA-256 (`cluaiz 0.3.0 (beta)`): `f6d37730321fa99f0bea3201fb0ca2544b712f2ef80649315224d01142a73054`.
Test VMs used sequentially (`CLUAIZ_PORT=8011`, isolated `CLUAIZ_HOME`, `~/.cluaiz` and `cluaiz-web` untouched, no Engine source edits):
- Phase 1 (CPU + Docker DBs): `cluaiz-r104` (`us-central1-a`, `e2-standard-8`, 8 vCPU, 31 GiB RAM, Ubuntu 24.04.5 LTS, Docker 29.1.3) — runtime ~45 min, estimated compute cost ~\$0.20, **TERMINATED**.
- Phase 2 (NVIDIA L4 GPU): `cluaiz-32gb` (`us-central1-c`, `g2-standard-8`, 8 vCPU, 31 GiB RAM, NVIDIA L4 23034 MiB VRAM, driver 620.70.06, CUDA UMD 13.5, Debian 13 kernel 6.12.118) — runtime ~53 min, estimated compute cost ~\$0.80, **TERMINATED**.

## Summary Table

| # | Area / Test | Result | Key Measurement / Detail | Evidence |
|---|---|---|---|---|
| 1 | `v0.3.0` Linux x64 release checksums & version | PASS | `cluaiz-0.3.0-linux-x64.tar.gz` + `llama-cuda13` + `onnx-cuda13` + `cudart13` all SHA-256 `OK`; `cluaiz 0.3.0 (beta)` | `results_cpu/checksum_cpu.txt`, `results_gpu/checksums_gpu.txt` |
| 2 | `b8d9c2fa` missing-repo pull refusal | PASS | `cluaiz pull nonexistent-owner-r143/nonexistent-repo-r143` exited `1`, reported HTTP 401 missing/private repo without false gated-repo license prompt | `results_cpu/pull_missing_b8d9c2fa.txt` |
| 3 | CEP `rpc.discover` & `v0.3.0` removals | PASS | `177` CEP methods discovered; `flows.list` and `memory.list` return `-32601 Method not found` | `results_cpu/core_live.json` |
| 4 | `tokens.*` scoped API key lifecycle | PASS | `tokens.create` (`scopes: ["read"]`, `sources: "loopback"`) allowed `models.list`, refused `notes.create` (`-32002 needs write`) and `tokens.list` (`-32002 needs owner`); `tokens.rotate` & `tokens.revoke` immediately returned HTTP `401 unauthorized` on old keys (`tokens.show` failed `-32602` in script due to passing `name` instead of `token`) | `results_cpu/core_live.json` |
| 5 | Chat non-stream, stream, context report | PASS | `qwen3-0.6b-gguf-Q4_K_M`: `READY` non-stream, `8` SSE chunks with `[DONE]`, `context.report` `ok` | `results_cpu/core_live.json` |
| 6 | Built-in tools (`qwen3-4b-gguf-Q4_K_M`) & memory | PASS | `6` tool call + tool result event pairs recorded; notes create/replace/invalidate + tool-created notes survived server restart | `results_cpu/core_live.json` |
| 7 | Workspace rename + `automations.*` + embeddings | PASS | Project rename moved `hello.txt` + `.agents/memory/build-cmd.md`; `automations.save/run/runs/run_get` `succeeded` (`10 ms`, note `n:6` persisted across restart); `embeddings.put_document` + `embeddings.search` returned hit (`score 0.630`) | `results_cpu/core_live.json` |
| 8 | Live 12-kind DB parity: SQLite, PostgreSQL 16, MariaDB 10.11, MongoDB 8.0 (`kind: "document"`) | PASS | All 4 backends: `set_store` `ok`, `test_store` `ok`, `storage.copy` `files <-> db` copied all 12 record kinds (`not_copied: []`), `switch_primary` + restart kept sessions (`2` msgs), projects (`1`), agents (`1`), project memory (`1`), automations (`1`), automation runs (`1`), and notes (`2 -> 3 -> 4 -> 5`); `prompts.get` check in script read top-level `text` (`null`) instead of `result.prompt.text` | `results_cpu/db_live_parity.json` |
| 9 | Crate tests on `84e730ce` with Docker PG/MySQL/Mongo env vars | PASS | `cluaiz-agents --lib memory::`: `110 passed; 0 failed; 1 ignored` (MongoDB, Postgres, MySQL conformance + live DB embeddings passed); `cluaiz-automation-host`: `4 passed; 0 failed`; `cluaiz-api --lib`: `139 passed; 0 failed; 1 ignored`; `cluaiz-runtime`: `26 passed; 0 failed` | `results_cpu/test_memory_dbs.log`, `results_cpu/test_automation_host.log`, `results_cpu/test_api_lib.log`, `results_cpu/test_runtime.log` |
| 10 | Kokoro & Audio8 CPU speech synthesis | PASS | Both pulled (`EXIT=0`); `POST /v1/audio/speech` returned HTTP `200` JSON `data:audio/wav;base64,...` decoding to valid RIFF WAV (`Kokoro`: `3.84 s`, `139,244` WAV bytes; `Audio8`: `41.61 s`, `471,084` WAV bytes) | `results_cpu/core_live.json`, `results_cpu/pull_*.txt` |
| 11 | GPU offload (`libggml-cuda.so`) on NVIDIA L4 | PASS | `phi-4-mini-instruct-gguf-Q4_K_M` (`33/33` layers, `2368.57 MiB` + `1024 MiB` KV) & `embeddinggemma-300m-gguf-Q8_0` (`25/25` layers, `311.97 MiB`) offloaded cleanly | `results_gpu/gpu_server_soak_excerpt.log` |
| 12 | GPU ONNX `CUDAExecutionProvider` speech (Kokoro & Audio8) | PASS (with note) | Initial speech request ran while Engine auto-downloaded cuDNN `v9.13.0.50` (`611.6 MB`, missing from `cudart13` tarball). Post-install verification (`onnx_cuda_verify_excerpt.log`) registered `CUDAExecutionProvider` + cuDNN `91300`: `Kokoro` HTTP `200` in `2.82 s`, `Audio8` HTTP `200` in `10.34 s` (`4.02x` faster than CPU `41.61 s`; script threw `data:audio/wav;base64,` prefix decode error after receiving HTTP 200 JSON) | `results_gpu/onnx_cuda_verify.json`, `results_gpu/onnx_cuda_verify_excerpt.log` |
| 13 | Queue overflow `HTTP 429 busy` + `Retry-After` | PASS | With `serving.slots=1, max_queued=1, per_org_max_queued=1` and 10 concurrent barrier requests: `2` returned `200`, `8` returned `429` with `retry-after: 30` and `{"error":{"code":"busy",...}}` | `results_gpu/gpu_summary.json` |
| 14 | Multi-user `serving.slots=8` burst | PASS | `8/8` concurrent chat turns completed `200` in `1.86–2.59 s`; server logs show all 8 batch slots (`Slot 0..7`) running simultaneously at `~38–42 t/s` per slot | `results_gpu/gpu_summary.json`, `results_gpu/gpu_server_soak_excerpt.log` |
| 15 | 30-minute mixed GPU soak (`chat`, `tool`, `embed`, 6 users) | PASS | `30.03 min`: `chat=2,469` (`0` err), `tool=3,779` (`3,779` `tool_calls_ok`, `0` err), `embed=98,971` (`0` err); RAM flat `1,586–1,611 MB`; VRAM flat `4,400 MiB`; FDs `53–61` | `results_gpu/soak_timeseries.jsonl`, `results_gpu/gpu_summary.json` |
| 16 | **BUG 1:** ONNX TTS model ID sent to `/v1/chat/completions` | FAIL (Engine crash) | Deterministic server `SIGABRT` (`exit_code: -6`) at `/home/runner/work/cluaiz/cluaiz/engine/llama/llama.cpp/common/chat.cpp:1012: GGML_ASSERT(model != nullptr) failed` | `results_cpu/crash_repro.json`, `results_cpu/crash_repro_server.log`, `results_cpu/initial_tts_chat_crash.log` |
| 17 | **BUG 2:** `cluaiz list` shows `0.00 GB` for `audio8-tts-preview-0.6b-onnx-int4` | FAIL (minor CLI display) | Actual size on disk is `561 MB` across `.onnx` / `.onnx.data` / `tokenizer.json`, but `cluaiz list` prints `0.00 GB` | `results_cpu/models_list_after.txt`, `results_cpu/pull_audio8_initial.txt` |

## Bugs and Notable Observations Found

1. **Confirmed Bug — Server Crash (`SIGABRT`) when an ONNX TTS model is passed to `/v1/chat/completions`:**
   - **Reproduction:** Start `cluaiz serve` (`v0.3.0`) with `audio8-tts-preview-0.6b-onnx-int4` installed (`category: "tts"`, `format: "onnx"`). Send `POST /v1/chat/completions` with `"model": "audio8-tts-preview-0.6b-onnx-int4"`.
   - **Expected:** HTTP `400` / invalid-model-category error rejecting a non-chat ONNX model cleanly.
   - **Actual:** Engine logs `Model override requested. Resolved 'audio8-tts-preview-0.6b-onnx-int4' to ".../slow_ar_int4.onnx"`, hits `[cluaiz] llama.cpp aborted: /home/runner/work/cluaiz/cluaiz/engine/llama/llama.cpp/common/chat.cpp:1012: GGML_ASSERT(model != nullptr) failed`, and terminates with `SIGABRT` (`-6`). Observed identically on initial run (`results_cpu/initial_tts_chat_crash.log`) and isolated reproduction (`results_cpu/crash_repro.json`, `results_cpu/crash_repro_server.log`).
2. **Confirmed Minor Bug — `cluaiz list` displays `0.00 GB` for Audio8:**
   - Pull downloads `8` files (`0.60 GB` declared / `561 MB` on disk), but `cluaiz list` shows `0.00 GB` (`results_cpu/models_list_after.txt`).
3. **Packaging / Runtime Observation — `cudart13` release pack omits cuDNN 9:**
   - Installing `cluaiz-0.3.0-linux-x64.tar.gz`, `llama-cuda13`, `onnx-cuda13`, and `cudart13` enables llama.cpp CUDA immediately, while ONNX TTS falls back to `CPUExecutionProvider` on its first call and downloads `cudnn v9.13.0.50` (`611.6 MB`) in background into `$CLUAIZ_HOME/bin` before subsequent calls run on `CUDAExecutionProvider` (`results_gpu/gpu_server_1_excerpt.log`).

## Not Run / Untested in Run 143

- Full `cargo test` for remaining workspace crates (`--workspace`) and App UI (`cluaiz-app`).
- Cloud/external API provider keys (`OpenAI` / `Anthropic` / `Groq` `413` bug noted in `status.md`).
- S3 object-store live container (`objects` conformance ran locally only without `CLUAIZ_TEST_S3_URL`).
- Unprivileged `os_sandbox_real` on Debian 13 (last verified before release; Ubuntu 24.04 AppArmor blocks unprivileged userns by host policy).

## Large Raw Files Excluded from Git

Stored outside git on test VMs / local scratch (omitted to keep repo clean):
- `core_server_1.log` (`3,679,972` bytes — replaced by `results_cpu/core_server_1_excerpt.log`)
- `gpu_server_1.log` (`6,907,950` bytes — replaced by `results_gpu/gpu_server_1_excerpt.log`)
- `gpu_server_soak.log` (`31,162,385` bytes — replaced by `results_gpu/gpu_server_soak_excerpt.log`)
- `onnx_cuda_verify.log` (`738,132` bytes — replaced by `results_gpu/onnx_cuda_verify_excerpt.log`)
- Raw JSON-wrapped WAV payloads `speech_kokoro.wav` (`185,830` bytes) and `speech_audio8.wav` (`628,289` bytes) — decoded and verified (`RIFF...WAVE`, `139,244` and `471,084` WAV bytes respectively) before omission.
