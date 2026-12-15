# Run 134 — Cluaiz Engine Cloud Verification

- **Date:** 2026-12-13 UTC (`03:06:45Z` – `07:05:17Z`, ~3h 58m, estimated ~\$3.60)
- **VM:** `cluaiz-32gb` (`us-central1-c`, `g2-standard-8`, 8 vCPU, 31 GiB RAM, NVIDIA L4 23034 MiB VRAM, driver `620.70.06`, Debian `6.12.118+deb13-cloud-amd64`)
- **Base commit:** `5a915a8e2fcb6d3065b2252db2176b8ce391a012` + pending working tree (`tracked.patch` SHA-256 `fbfa375417ab8fe25edffe029c1cd20001e6a8c5bcf4836ae069c373b3952bc9`, `untracked.tar.gz` SHA-256 `7c30731805c83366e129fb10ddfd2ac36dec430cf930b412298b7a964516749b`, 50 modified tracked + 3 untracked files)
- **Isolated test home & port:** `CLUAIZ_HOME=~/r134/home`, `~/r134/home_clean`, port `8011` (`~/.cluaiz` and port `8000` untouched)
- **Preserved preflight:** `preflight.log` (earlier CLI login failure preserved)

## 1. Release Build & Binary

- `cargo build -p cmd --release`: **PASS** (`BUILD_EXIT=0`, `03:13:02Z` -> `03:19:09Z`)
- Binary SHA-256: `058f040f5f31ef6f5a6eaade796d43beceb1afd30442efd5ecdfacfaad74714c` (`results/binary_sha256.txt`)

## 2. Crate Tests (`cargo test --release -p <crate>`)

| Crate | Passed | Failed | Ignored | Status | Evidence |
|---|---:|---:|---:|---|---|
| `cluaiz-agents` | 303 | 0 | 6 | **PASS** | `results/test_cluaiz-agents.log` |
| `cluaiz-api` | 172 | 0 | 15 | **PASS** | `results/test_cluaiz-api.log` |
| `cluaiz-runtime` | 26 | 0 | 0 | **PASS** | `results/test_cluaiz-runtime.log` |
| `cluaiz-automation-host` | 3 | 0 | 0 | **PASS** | `results/test_cluaiz-automation-host.log` |
| **Total** | **504** | **0** | **21** | **PASS** | `results/test_summary.txt` |

Note: Ignored tests are DB-integration tests marked `#[ignore]` requiring external database fixtures.

## 3. Named Regression Tests

| Test | Crate | Result | Evidence |
|---|---|---|---|
| `linked_project_facts_copy_with_their_native_location` | `cluaiz-agents` | **PASS** (1 passed) | `results/named_regressions.log` |
| `whole_store_copy_moves_native_notes_to_databases_and_back` | `cluaiz-agents` | **PASS** (1 passed) | `results/named_regressions.log` |
| `test_flush_reports_a_pending_session_without_an_id` | `cluaiz-agents` | **PASS** (1 passed) | `results/named_regressions.log` |
| `automation_files_and_settings_across_homes` | `cluaiz-automation-host` | **PASS** (1 passed) | `results/named_regressions.log` |
| `test_tool_continuation_sends_only_the_remaining_explicit_budget` | `cluaiz-api` | **PASS** (1 passed) | `results/named_regressions.log` |
| `test_copy_refuses_divergent_session_even_at_the_same_length` | `cluaiz-api` | **PASS** (1 passed) | `results/named_divergent.log` |
| `test_context_reports_stay_with_their_request_after_both_jobs_end` | `cluaiz-runtime` | **PASS** (1 passed) | `results/named_context.log` |

## 4. Live E2E, Storage Copy & Model Switching

| Check | Result | Details | Evidence |
|---|---|---|---|
| Health (`/health`) | **PASS** | HTTP 200, `Cluaiz Engine 0.2.0 alpha` | `results/live_e2e_results.json` |
| `models.list` | **PASS** | 6 models listed | `results/live_e2e_results.json` |
| Two-session chat + context reports | **PASS** | Both sessions replied and returned `engine.context` | `results/live_e2e_results.json` |
| Live tool call (`get_weather`) | **PASS** | 1 tool call parsed (`qwen3-0.6b-gguf-Q4_K_M`) | `results/live_e2e_results.json` |
| Notes CRUD | **PASS** | Notes created & persisted across restart | `results/live_clean_results.json` |
| `storage.copy` (`files` -> `local-db`) after stateless chat | **FAIL (Engine Bug)** | `-32005 copy_incomplete`: `Records did not copy from 'files' to 'local-db': Activity organisation` | `results/live_e2e_results.json` |
| `storage.copy` (`files` -> `local-db`, 2x idempotent) with `session_id` | **PASS** | 1st copy: 1 session, 7 events, user=1, org=1, org_rules=1, activity=2, note=2, note_sequence=1; 2nd copy: 0 events added | `results/live_clean_results.json` |
| `storage.switch_primary` (`files` -> `local-db`) + restart | **PASS** | Switched to `local-db`, 4 session messages survived restart, post-switch note succeeded | `results/live_clean_results.json` |
| `storage.copy` (`local-db` -> `files`) | **PARTIAL** | Sessions/user/org/activity/notes copied (`events_added: 0`), `not_copied: ["project_memory", "automation", "automation_run"]` | `results/live_clean_results.json` |
| Model switch (`qwen3-1.7b-gguf-Q4_K_M` -> `qwen3.5-2b-mtp-gguf-Q4_K_M`) | **PASS** | Switched on same session, remembered `PINEAPPLE` | `results/live_clean_results.json` |
| `granite_tool_history_probe.py --runs 3` (`granite31-3b-a800m-iq4xs`) | **BLOCKED** | `granite31-3b-a800m-iq4xs` not in VM cache and `cluaiz pull granite31-3b-a800m-iq4xs` returned `no matching catalogue ID` | `results/pull_granite.log`, `results/granite_probe.out` |

## 5. Genuine Engine Bug Found

- **What failed:** `storage.copy` and `storage.switch_primary` fail with `-32005` (`copy_incomplete`: `"Records did not copy from 'files' to 'local-db': Activity organisation"`) whenever any prior `/v1/chat/completions` call was made without a `session_id`.
- **Reproduction:**
  1. Start Engine with fresh `CLUAIZ_HOME`.
  2. Call `POST /v1/chat/completions` without `session_id` (e.g. a stateless tool call).
  3. Inspect `$CLUAIZ_HOME/memory/activity/YYYY-MM/YYYY-MM-DD.jsonl` — the written line omits `"org"` and `"user"` (observed: `{"agent":"main","model":"qwen3-0.6b-gguf-Q4_K_M","kind":"model_call","where":"local","input_tokens":154,"output_tokens":19,"ms":584,"ts":"2026-12-13T06:57:24.433Z","id":"act_e83a007499ab4ff486532136ec6dd107"}`).
  4. Configure SQLite store via `storage.set_store` and run `storage.copy` (`files` -> `local-db`) or `storage.switch_primary`.
- **Expected:** `storage.copy` succeeds (or activity writer records default `"org"` / reader handles missing `"org"`).
- **Actual:** Fails with `"Records did not copy from 'files' to 'local-db': Activity organisation"`.
- **File & line:** `agents/src/memory/activity.rs:149` (`anyhow::ensure!(line["org"].is_string(), "Activity organisation");`).
- **Classification:** Engine bug.

## 6. VM Shutdown Evidence

- `cluaiz-32gb` stopped at `2026-12-13T07:05:17Z`.
- Verified via `gcloud compute instances list`: `cluaiz-32gb` is `TERMINATED`, `cluaiz-l4b`/`cluaiz-mu-cpu`/`cluaiz-r104` are `TERMINATED`, and `cluaiz-web` is untouched (`RUNNING`).
