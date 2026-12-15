# Run 136 — Closing Run 135 Gaps (MongoDB Live, 4B Tools, L4 CUDA Submodule Build)

- **Date:** 2026-12-13 UTC
- **Source:** Same Run 134/135 working tree (`5a915a8e2fcb6d3065b2252db2176b8ce391a012` + `tracked.patch` + `untracked.tar.gz`)
- **VMs:**
  - `cluaiz-r104` (`us-central1-a`, CPU): MongoDB live E2E + 4B built-in tools test (using existing Run 135 binary `787e39b2...`)
  - `cluaiz-l4b` (`us-central1-a`, NVIDIA L4): `git submodule update --init --recursive` + CUDA release build (`d1b960e45ee956660f705fdfb04313fd7b03749043f12c1cedaa8c0f00887de5`)
- **Isolation:** `CLUAIZ_HOME` under `~/r136/home_*`, port `8011` (`~/.cluaiz`, port `8000`, `cluaiz-web` untouched)

---

## 1. MongoDB Live E2E (`cluaiz-r104`, `results/mongo_live.json`)

Using `kind: "document"` and `mongodb://127.0.0.1:37017/cluaiz_r136` with `session_id` on every chat:

| Step | Result | Details |
|---|---|---|
| Seed session + chat + note | **PASS** | `chat_ok: true`, `note_ok: true` |
| `storage.set_store` (`kind: "document"`) | **PASS** | `{"name": "mongo", "saved": true}` |
| `storage.copy` (`files` -> `mongo`) | **PASS** | `sessions: 1, checked: 1, events_added: 2, failed: []`, `user/org/org_rules/activity/note/note_sequence = 1`, `not_copied: []` |
| `storage.copy` (`mongo` -> `files`) | **PASS** | `sessions: 1, checked: 1, events_added: 0, failed: []`, `not_copied: ["project_memory","automation","automation_run"]` |
| `storage.switch_primary` (`files` -> `mongo`) | **PASS** | `switched: true` |
| Restart & read back | **PASS** | `after_restart_msgs: 2`, `after_restart_notes: 1` |

---

## 2. Built-in Tools with 4B Model (`qwen3-4b-gguf-Q4_K_M`, `results/tools_4b.json`)

With `qwen3-4b-gguf-Q4_K_M` (`>= 4B` weights), `context_report.tools.small_model.left_out` was `[]` (all built-in tools offered in chat):

| Tool Requested | `left_out` | Finish Reason | Observed Outcome |
|---|---|---|---|
| `remember` | `[]` | `stop` | **PASS** — saved note (`notes_after: 2`, masala chai preference saved) |
| `recall` | `[]` | `stop` | **PASS** — recalled masala chai preference |
| `open_memory` | `[]` | `stop` | **PASS (executed)** — tool invoked; model passed `"test-cmd"` instead of memory ref (`The reference "test-cmd" is not a valid memory reference`) |
| `read_item` | `[]` | `stop` | **PASS** — read `.agents/rules/style.md` (`The rule "style" specifies that functions should be kept short.`) |
| `task_update` | `[]` | `stop` | **PASS** — noted task `"Verify 4B tools"` |
| `forget` | `[]` | `stop` | **PASS (executed)** — tool invoked; model passed `"n:1"` (`The note "n:1" does not exist in the current context`) |

---

## 3. L4 GPU CUDA Submodule Build & Model Catalogue (`cluaiz-l4b`)

- **`git submodule update --init --recursive`:** **PASS** (`results_l4/submodule.log`)
- **`cargo build -p cmd --release` (CUDA):** **PASS** (`BUILD_EXIT=0` in 37m 17s, binary SHA-256 `d1b960e45ee956660f705fdfb04313fd7b03749043f12c1cedaa8c0f00887de5`, `results_l4/build_l4.log`, `results_l4/binary_sha256_l4.txt`)
- **Model Catalogue Pulls (isolated `~/r136/home_pull`):**
  - `cluaiz pull qwen3.5-2b-mtp-gguf-Q4_K_M` -> `no matching catalogue ID` (`results_l4/pull_mtp.log`)
  - `cluaiz pull granite31-3b-a800m-iq4xs` -> `no matching catalogue ID` (`results_l4/pull_granite.log`)
  - `cluaiz pull qwen3:0.6b` -> `no matching catalogue ID` (`results_l4/pull_qwen06b.log`)
- **`mtp_contract -- --ignored` & Granite probe on `cluaiz-l4b`:** **BLOCKED** (models unavailable from registry via those IDs).

---

## 4. VM Shutdown Evidence

Verified via `gcloud compute instances list`:
- `cluaiz-r104`: `TERMINATED`
- `cluaiz-l4b`: `TERMINATED`
- `cluaiz-32gb`: `TERMINATED`
- `cluaiz-mu-cpu`: `TERMINATED`
- `cluaiz-web`: `RUNNING` (untouched)
