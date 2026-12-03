# Run 90: chat stores, projects and the App chat import, end to end

Date: 2026-12-03. Machine: Windows 11 laptop (RTX 3050 4 GB), Engine debug build of this commit
(`cargo build -p cmd`), isolated `CLUAIZ_HOME`, port 8011. Database servers in WSL (Ubuntu 24.04):
Postgres 16 and MariaDB from the Ubuntu packages. Model for the chat part: Qwen3 1.7B IQ4_XS.

## What was tested and the result

| Part | Script | Result |
|---|---|---|
| Chat headers, the App's message view, pages, blobs, delete | `scripts/e2e.py chats` | 12 of 12 passed (`results/e2e-all.out`) |
| Projects: create, link (found again by path), rename (folder moves, id stays), stale revision, open, groups, remove (files kept) | `scripts/e2e.py projects` | 9 of 9 passed |
| SQLite as the only primary (no chat files on disk), files as a replica, `never_remote`, primary switch with copy check, bad rule refused | `scripts/e2e.py stores` | 9 of 9 passed |
| Import of the App's old chats (four folders, read-only), second run adds nothing, every message and header present | `scripts/e2e.py import` | 44 chats, 203 messages; 4 of 4 passed |
| Postgres as a remote primary with a files replica; Postgres stopped under a running chat, then started | `scripts/e2e.py remote` | 5 of 5 passed (`results/e2e-remote.out`): while down, the save was accepted and 2 events waited in the outbox; after the restart the queue emptied and both messages were there once |
| One chat with 100,000 events through CEP | `LONG_EVENTS=100000 scripts/e2e.py long` | written in 48 s; last page of 50 in 46, 63 and 45 ms (`results/e2e-long.out`) |
| Two chats in two linked projects at the same time with a real model; each project's AGENTS.md holds a different code word | `scripts/project_chat.py` | 6 of 6 passed (`results/project_chat.out`): each answer had its own project's word and not the other's; the chat header names its project; a chat without a project got neither word |

Store contract against real servers (same machine, same day):
`CLUAIZ_TEST_POSTGRES_URL=postgres://… CLUAIZ_TEST_MYSQL_URL=mysql://… cargo test -p cluaiz-agents --lib memory::backends::sql -- --nocapture`
printed "conformance passed" for Postgres and MySQL (MariaDB). The first MySQL run failed: the
generic driver reads MySQL's `LONGTEXT` as bytes; fixed (`text()` in `sql.rs`) and run again.

Scale of the files store (unit test, debug build, 1,000,000 events):
`cargo test -p cluaiz-agents --lib memory::store::scale -- --ignored --nocapture`: last page 21 ms
at 1,000 events and 39 ms at 1,000,000; first append after a restart 25 ms and 19 ms. Before the fix
that reads the open segment backwards, the last page at 1,000,000 events took 1,028 ms.

## Found and fixed during the run

- Saving the App's messages while the remote primary was down failed after a 10 s wait: the save
  read the chat first. Now the outbox answers "not reachable now" at once for 15 s after a failure,
  and a save that cannot read the chat stores the messages as sent (deletions wait for the next save).
- The App's index listed chats whose folders were gone (18 of 44): they are imported as headers
  only; a second run skipped them again instead of importing them twice.

## Not tested

- MongoDB and S3-compatible object stores against real servers: the tests exist
  (`CLUAIZ_TEST_MONGODB_URL`, `CLUAIZ_TEST_S3_URL`), no server was installed on this machine.
- 1,000,000 events through CEP (100,000 were); the store itself was tested at 1,000,000.

## How to run again

1. `cargo build -p cmd`; start `target/debug/cluaiz.exe serve` with `CLUAIZ_HOME=<empty test folder>`,
   `CLUAIZ_PORT=8011`, `CLUAIZ_HOST=127.0.0.1`, `CLUAIZ_NONINTERACTIVE=1`.
2. `CLUAIZ_HOME=<same folder> python scripts/e2e.py all` (set `IMPORT_ROOTS` to `;`-separated
   folders that hold App chats to import more than the default places).
3. Postgres: `PG_URL=postgres://user:pass@127.0.0.1:5432/db python scripts/e2e.py remote` (the
   script stops and starts `postgresql` in WSL).
4. Chat with projects: put a model in `config/model_registry.json` of the test home, then
   `python scripts/project_chat.py`.
