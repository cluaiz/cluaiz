# Run 103 (2026-12-05): embeddings in every session store

Windows 11 laptop (the owner's machine; isolated `CLUAIZ_HOME` under `%TEMP%\cluaiz-run103\`, port 8011;
port 8000 and `~/.cluaiz` not touched). Debug build `cargo build -p cmd` of the working tree on top of
commit 885a9acc. Databases in WSL Ubuntu 24.04: PostgreSQL 16.15, MariaDB 10.11.14, MongoDB 7.0.14
(`scripts/setup_wsl_databases.sh`). Embedding models pulled into the test home with `cluaiz pull`:
`CompendiumLabs/bge-small-en-v1.5-gguf` Q4_K_M (384 dims) and `second-state/All-MiniLM-L6-v2-Embedding-GGUF`
Q4_K_M (384 dims), on the CPU (`embeddings.device: cpu`).

## Results

| Test | Result | Raw output |
|---|---|---|
| Unit tests `cluaiz-agents` | 233 passed, 1 failed, 3 ignored: `terminal_runner::a_timeout_also_ends_what_the_command_started` fails under the full parallel run and passes alone twice (`execution/`, not touched here) | `raw/unit_agents.out`, `raw/unit_agents_first.out` |
| Unit tests `cluaiz-core`, `cluaiz-api`, `cep_docs` | 70, 115 (1 ignored), 1 passed | `raw/unit_core.out`, `raw/unit_api.out`, `raw/cep_docs.out` |
| Store tests on live servers (`memory::`, 4 threads): conformance on Postgres, MariaDB, MongoDB; embeddings lifecycle (edits, retractions, compaction summary, model change, notes) on Postgres, MariaDB, MongoDB, the plugin store and the files store | 59 passed, 0 failed, 1 ignored | `raw/live_stores_memory_tests.out` |
| End to end through the Engine (`scripts/e2e_embeddings.py 3000`) | 20 checks, 0 failed | `raw/e2e_embeddings.out` |
| One-off move of `memory/vectors/*.json` (`scripts/move_vectors_test.py`) | 5 checks, 0 failed | `raw/move_vectors_test.out` |

End to end, in numbers:

- 10 App messages embedded by the background queue 2.1 s after `sessions.put_messages`.
- "which port do deploys use?" found "Deploys go to port 8011 on the staging box." first (cosine 0.757, bge-small).
- An edit (a new version of the message) replaced the old vector in search; a deletion and
  `embeddings.remove_document` removed it; a document was found by its section.
- User `u_token_alice` saw only her session; the owner did not see hers; naming the owner's session as
  alice gave `session_not_found`.
- Model change bge-small to all-MiniLM: with one text a minute the session kept answering from the old
  model; after the reindex the new model served.
- Restart: 3 sessions read again in 3.1 s, 0 texts embedded again.
- 3,000 messages: 243.8 s, 12.3 texts a second; the default `max_texts_per_minute` (600 per
  fixed one-minute window; 5 windows started in the 243.8 s) was the limit (`queue.state` "waiting"); search over the 3,000 vectors with the query embedded: p50 75 ms, max 800 ms
  (the first search builds the index).
- `max_texts_per_minute: 60`: 60 texts per minute window, then the next 40 (samples in the output).

## Found and fixed in this run

| What | Where | Fix |
|---|---|---|
| Two connections creating the tables of an empty Postgres database at once: one failed with `duplicate key value violates unique constraint "pg_type_typname_nsp_index"` | `agents/src/memory/backends/sql.rs` | the tables are created in one transaction under `pg_advisory_xact_lock` (commit 885a9acc) |
| Search over 3,000 messages took p50 509 ms: each search worked out the serving model by reading every text of the log | `api/src/handlers/embedding_index.rs` | the serving model is kept per session and last seq: p50 75 ms (`raw/e2e_embeddings_before_fix.out` has the 509 ms run) |
| The queue read a session again after every batch | same | the queue keeps the session's pending texts (within `max_ram_mb`) and embeds them batch by batch |
| MariaDB looked up the Windows host's name on every connection, past the 10 s connect timeout of the store tests | test setup only | `skip-name-resolve` in the WSL test server |

## Not covered in this run

- S3 (objects store): MinIO's download URLs return HTTP 410, and downloading another S3 server binary was
  refused by the session's permission check. `embedding` events are never moved to blobs, so the objects
  store holds no vectors; its own tests last ran in run 101.
- A small VM (2 vCPU, 4 GB) and a GPU machine: not run; `device: gpu` not measured.
- Release build numbers: all numbers above are from a debug build.

## Rerun

```bash
wsl -d Ubuntu -u root -- bash scripts/setup_wsl_databases.sh   # once; keep a WSL session open (mongod runs in it)
bash scripts/run_store_tests.sh "$PWD/raw/live_stores_memory_tests.out"
CLUAIZ_HOME=$TEMP/cluaiz-run103/models cluaiz pull CompendiumLabs/bge-small-en-v1.5-gguf
CLUAIZ_HOME=$TEMP/cluaiz-run103/models cluaiz pull second-state/All-MiniLM-L6-v2-Embedding-GGUF
cd scripts && python e2e_embeddings.py 3000 && python move_vectors_test.py
```
