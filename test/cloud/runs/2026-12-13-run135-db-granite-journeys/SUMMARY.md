# Run 135 — Cluaiz Engine Cloud Verification (DB Suite, Granite Probe, Beta Journeys)

- **Date:** 2026-12-13 UTC
- **Base commit + patch hashes:** `4686626a98ef454746733c46e7e8b56380001f4f`, `tracked.patch` SHA-256 `fbfa375417ab8fe25edffe029c1cd20001e6a8c5bcf4836ae069c373b3952bc9`, `untracked.tar.gz` SHA-256 `eb94cfec8d0f756a723056335f9a08ae7a80a3dd48d1e64407857c5392510349`
- **VMs:**
  - Part 1 & Part 3: `cluaiz-r104` (`us-central1-a`, `e2-standard-8`, 8 vCPU, 31 GiB RAM, Ubuntu 24.04) — CPU build (`--no-default-features`), binary SHA-256 `787e39b28feaba594b0d5fafd560f545129713b9d7811849dd65f72700add37d` (`results/binary_sha256.txt`)
  - Part 2: `cluaiz-l4b` (`us-central1-a`, `g2-standard-8`, NVIDIA L4 23034 MiB VRAM, driver `580.178.04`, Ubuntu 24.04)
- **Isolation:** `CLUAIZ_HOME` under `~/r135/home_*`, port `8011` (`~/.cluaiz` and port `8000` untouched; `cluaiz-web` untouched)

---

## Part 1: Database Suite (Docker Postgres 16, MariaDB 10.11, MongoDB 8.0)

Docker containers on isolated host ports (`postgres:16` on `15432`, `mariadb:10.11` on `13306`, `mongo:8.0` on `37017` — host `5432/3306/27017` were occupied): `results/docker_ps.txt`.
Env vars set: `CLUAIZ_TEST_POSTGRES_URL`, `CLUAIZ_TEST_EMBED_POSTGRES_URL`, `CLUAIZ_TEST_MYSQL_URL`, `CLUAIZ_TEST_EMBED_MYSQL_URL`, `CLUAIZ_TEST_MONGODB_URL`.

### 1A. Crate Tests with Live DBs (`results/test_memory_dbs.log`, `results/test_summary.txt`)

- `cluaiz-agents --lib -- memory:: --nocapture`: **107 passed, 0 failed, 1 ignored (`test_a_million_events_open_and_append_stay_flat`)**, `EXIT_memory_dbs=0`.
- `cluaiz-api`: **172 passed, 0 failed, 15 ignored**, `EXIT_cluaiz-api=0`.
- `cluaiz-automation-host`: **3 passed, 0 failed, 0 ignored**, `EXIT_cluaiz-automation-host=0`.

#### Per-Database Test Proof (from `results/test_memory_dbs.log`)

| Test Name | Postgres | MySQL (MariaDB 10.11) | MongoDB 8.0 | Proof Line in `test_memory_dbs.log` |
|---|---|---|---|---|
| `memory::backends::sql::tests::test_server_sql_conformance` | **PASS** | **PASS** | N/A | `CLUAIZ_TEST_POSTGRES_URL: conformance passed`, `CLUAIZ_TEST_MYSQL_URL: conformance passed` |
| `memory::backends::document::tests::test_document_store_conformance` | N/A | N/A | **PASS** | `mongodb: conformance passed` |
| `memory::embeddings::tests::test_embeddings_on_live_databases` | **PASS** | **PASS** | **PASS** | `CLUAIZ_TEST_EMBED_POSTGRES_URL: embeddings passed`, `CLUAIZ_TEST_EMBED_MYSQL_URL: embeddings passed`, `mongodb: embeddings passed` |
| `memory::backends::sql::tests::test_two_writers_on_one_database_keep_every_event_once` | **PASS** | N/A | N/A | `postgres: two writers passed` |

### 1B. Non-DB Failure & Sandbox `#[ignore]` Tests (`cluaiz-agents`)

- **Real Engine Failure:** `execution::terminal_runner::tests::a_timeout_also_ends_what_the_command_started` — **FAIL** both in full crate run and standalone (`EXIT_timeout_test=101`, `results/test_terminal_timeout.log`).
  - File & line: `agents/src/execution/terminal_runner.rs:441:13` (`child survived timeout`).
  - Reproduction: `cargo test --release --no-default-features -p cluaiz-agents --lib -- execution::terminal_runner::tests::a_timeout_also_ends_what_the_command_started --nocapture` on Ubuntu 24.04 (`cluaiz-r104`).
- **Sandbox `#[ignore]` (`os_sandbox_real -- --ignored`):** **0 passed, 2 failed** (`real_confinement`, `git_hooks_are_read_only`), `results/test_os_sandbox_real.log`.
  - Cause: Ubuntu 24.04 AppArmor unprivileged userns restriction (`bwrap: setting up uid map: Permission denied`), so `SandboxBackend` returned `None` (`agents/tests/os_sandbox_real.rs:15:5`).

### 1C. Live DB End-to-End (`results/part1_live_dbs.json`, `session_id` on every chat)

| Database | `storage.set_store` | `storage.copy` (`files->db`) | `storage.copy` (`db->files`) | `storage.switch_primary` | Restart Readback |
|---|---|---|---|---|---|
| **Postgres 16** | **PASS** | **PASS** (2 events, user/org/org_rules/activity/note/note_sequence=1) | **PASS** (`not_copied: ["project_memory","automation","automation_run"]`) | **PASS** (`switched: true`) | **PASS** (2 msgs, 1 note) |
| **MySQL (MariaDB 10.11)** | **PASS** | **PASS** (2 events, same records) | **PASS** (`not_copied: ["project_memory","automation","automation_run"]`) | **PASS** (`switched: true`) | **PASS** (2 msgs, 1 note) |
| **MongoDB 8.0** | **FAIL (test script kind)** | **NOT RUN** | **NOT RUN** | **NOT RUN** | **NOT RUN** |

- Note on MongoDB live: `part1_live_and_part3.py` passed `"kind": "mongodb"`, whereas CEP `storage.set_store` expects `"kind": "document"` (`-32602 Unknown store kind 'mongodb': files, sql, document, objects or plugin`).
- Known Run 134 bug (`agents/src/memory/activity.rs:149`) avoided by passing `session_id` on every chat call.

---

## Part 2: Granite Probe & GPU/Model `#[ignore]` Tests (`cluaiz-l4b`)

- **CUDA build on `cluaiz-l4b`:** `BUILD_EXIT=101` (`results_l4/build_l4.log`) compiling `llama-engine` (`src/ffi/chat_bridge.cpp`), because `git checkout -f` synced the superproject without `git submodule update` for `engine/llama/llama.cpp`.
- **Catalogue lookup (no guessing):**
  - `cluaiz list` -> `No models installed. Download one with cluaiz pull <id>.` (`results_l4/cluaiz_list.txt`)
  - CEP `models.list` -> `{"id":1,"jsonrpc":"2.0","result":[]}` (`results_l4/cep_models_list.json`)
  - `cluaiz pull granite31-3b-a800m-iq4xs` -> `-> no matching catalogue ID` / `No matching Cluaiz model ID 'granite31-3b-a800m-iq4xs'.` (`results_l4/pull_granite_exact.txt`)
- **`granite_tool_history_probe.py --runs 3`:** **BLOCKED** (`granite31-3b-a800m-iq4xs` not in catalogue).
- **GPU/Model `#[ignore]` tests (`MTP, TTS, ONNX speech/image, GGUF embedding, media`):** **BLOCKED** (requires `CLUAIZ_MEDIA_TEST_HOME` / `CLUAIZ_MTP_TEST_HOME` / `CLUAIZ_TTS_ENGINE_MODEL` / `CLUAIZ_TTS_ONNX_MODEL` / `CLUAIZ_GGUF_EMBEDDING_MODEL` and catalogue/HF packages not installed in isolated home).

---

## Part 3: Beta Regression Journeys (`results/part3_journeys.json`)

1. **Built-in tools via chat (`qwen3.5-2b-mtp-gguf-Q4_K_M`, default policy):**
   - `context_report.tools.small_model` reported `setting: "lean"`, `params: 1942653248`, `threshold_params: 2000000000`, `applied: true`, `left_out: ["read_item", "recall", "open_memory", "remember", "forget"]`.
   - Because `qwen3.5-2b-mtp-gguf-Q4_K_M` is `<2B` weights and default `small_model_tools` is `"lean"`, the Engine intentionally withheld those 5 built-in tools from the model; the model replied in plain text (`finish_reason: "stop"`). Request/response for all 6 prompts recorded in `results/part3_journeys.json`.
2. **Memory journey (CEP + restart):** **PASS**
   - `notes.create` (`n:1`) -> `notes.create(replaces: "n:1")` (`n:2`, `n:1` superseded) -> `notes.create` (`n:3`) -> `notes.invalidate` (`n:3` invalidated) -> `workspace.remember` (`build-tool`) -> server restart -> `notes.list` returned only `n:2`, `workspace.memory` returned `build-tool`.
3. **Workspace journey (create, rename, files, memory follows rename, restart):** **PASS**
   - `projects.create` (`Beta Journey Alpha`, `beta-journey-alpha-425b30`) -> `fs.write` (`hello.txt`, 15 bytes) -> `workspace.remember` (`build-tool`) -> `projects.update` (rename to `Beta Journey Renamed`, `revision: 2`) -> `fs.list` (`beta-journey-renamed/hello.txt`) + `workspace.memory` (`beta-journey-renamed/.agents/memory/build-tool.md`) + restart `projects.list` (`Beta Journey Renamed`).

---

## VM Shutdown Evidence

Both `cluaiz-r104` and `cluaiz-l4b` were stopped at the end of their parts; verified via `gcloud compute instances list`:
- `cluaiz-r104`: `TERMINATED`
- `cluaiz-l4b`: `TERMINATED`
- `cluaiz-32gb`: `TERMINATED`
- `cluaiz-mu-cpu`: `TERMINATED`
- `cluaiz-web`: `RUNNING` (untouched)
