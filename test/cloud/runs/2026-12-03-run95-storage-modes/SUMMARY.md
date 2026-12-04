# Run 95: storage modes (remote_cache) and organisation columns with row level security

Date: 2026-12-03. Windows 11 laptop, debug build, isolated home, port 8011. Postgres 16 and
MariaDB in WSL Ubuntu 24.04.

## What changed

- `remote_cache` mode: a rule with a remote primary and `local_cache: true` keeps a files copy of a
  session while it is used (`agents/src/memory/backends/cache.rs`). Writes go to the remote store
  (through its outbox) and then to the copy with the same ids and seqs. A session idle for
  `cache_idle_seconds` (setting, default 1800) loses its copy once the remote store has every event.
- SQL: `cluaiz_sessions` has `org_id` and `owner` columns. On Postgres, row level security on
  `cluaiz_sessions` and `cluaiz_events`: a role other than the Engine's (the table owner) sees only
  rows of the organisation set with `SET cluaiz.org_id = '<org>'`.

- Users, organisations and activity lines are copied to every database store of the default rule as
  records (`cluaiz_records` in SQL, the `cluaiz_records` collection in MongoDB, `store.put_record` /
  `store.records` for plugins), with row level security on Postgres. A background thread sends what
  changed after each change and once a minute; `storage.sync_status` shows each store.

## Results

| Test | Result |
| --- | --- |
| `scripts/e2e_cache.py` (storage.json: Postgres primary, `local_cache: true`, `cache_idle_seconds: 4`) | 12 checks, 0 failed ([e2e_cache.out](e2e_cache.out)) |
| `scripts/e2e_records.py` (storage.json: Postgres primary) | 7 checks, 0 failed ([e2e_records.out](e2e_records.out)) |
| `cargo test -p cluaiz-agents --lib memory::` with `CLUAIZ_TEST_POSTGRES_URL` | 44 passed, 1 ignored (Postgres conformance included) |
| Same with `CLUAIZ_TEST_MYSQL_URL` (MariaDB) | first failed with `expected to read 4 bytes, got 0 bytes at EOF`: WSL had stopped the idle distro. With `wsl -- sleep 300` running beside the test: the server test passed, and `memory::` with Postgres and MariaDB both set: 44 passed, 1 ignored. One earlier full run had `outbox::test_outbox_store_conformance` fail once at `store.rs:804`; it passed alone 3 times and in the next full run. Cause found in run 96: a send of a session deleted meanwhile; fixed there |

## How to rerun

1. A Postgres database and two roles (`cluaiz_t94` owner, `cluaiz_reader`), both with a password.
2. `<home>/config/storage.json`:
   `{ "stores": { "pg": { "kind": "sql", "url": "postgres://cluaiz_t94:<pw>@<wsl ip>:5432/cluaiz_t94" } }, "default": { "primary": "pg", "local_cache": true, "cache_idle_seconds": 4 } }`
3. `CLUAIZ_HOME=<home> CLUAIZ_PORT=8011 cluaiz serve`, then
   `CLUAIZ_HOME=<home> PG_PW=<pw> python scripts/e2e_cache.py` (it stops and starts `postgresql` in WSL).

## Not done in this run

- An organisation removed from disk keeps its record in the database (records are replaced, not
  deleted).
- MongoDB keeps the header as a document (with `org_id` and `owner` inside); no server was run.
