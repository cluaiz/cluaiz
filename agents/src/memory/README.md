<!-- name: agents/src/memory
description: Session memory: event logs in files or any configured store (SQL, document databases, plugins), the App's message view, durable notes, embeddings, execution records with secrets removed. -->

# Session memory (`agents/src/memory/`)

Session memory: each session's **event log** (what was said and done, in order, append-only), kept in
plain files by default or in the stores the user configures (`backends/`: SQLite, Postgres, MySQL,
MongoDB, a store plugin, object stores for blobs, several at once), from which the Chat Map (cards,
index, recall) is built; the **App's message view** of each session in the same log
(`app_messages.rs`); **durable notes** (facts and
preferences that outlive a session); **embeddings** of notes and project facts made once and kept; and
**execution records** with secrets taken out. The API chat (`api/src/handlers/chat/`), the CEP `sessions.*` and
`notes.*` methods and the terminal agent read and write through this folder.

## At a glance

- **Platform Support:** Windows, Linux, macOS (plain files, `zstd` for closed segments).
- **Reusability Level:** Internal library of `cluaiz-agents`, public to the API and the CLI.

## How it works

![A chat request is compared with the log (new, edited, retracted), secrets are redacted, and events are appended to events.jsonl; large payloads go to blobs; notes and vectors are separate files](../../../docs/assets/engine/memory-store.png)

## Interface
- **`mod.rs`:** `memory_root()` (`<CLUAIZ_HOME>/memory`), `session_stem(session_id)` (safe folder
  name of a session), re-exports.
- **`activity.rs`:** one line per action in `memory/activity/<yyyy-mm>/<yyyy-mm-dd>.jsonl` (model call with tokens and time, tool step, file touched, git commit / push, agent run, session deleted; numbers and a pointer, no text), with `month.json` and `overview.json` totals updated per line and rebuildable from the day files. Written by the chat pipeline (`api/src/handlers/chat/turn_end.rs`), `agents.run` and `sessions.delete`; read by CEP `activity.*`. Run 93: 7 lines from a real agents run, month and rebuild totals equal.
- **`agents.rs`:** agents inside a session: `agents/<name>/AGENT.md` (front matter name, description, role, model, tools, skills, agents; the text after it is the system prompt) next to the agent's own conversation, a session `<session>/agents/<name>` (kind `agent`, `parent`); agents nest (`raman/researcher`). CEP `agents.*` (`api/src/cep/methods/agents.rs`); run 93 `e2e_agents.py`: two agents, one nested, with Qwen3 4B, each answered with its own prompt and remembered its own conversation.
- **`directory.rs`:** users (`memory/users/<id>/user.json`) and organisations (`memory/orgs/<id>/org.json`, `AGENTS.md`), each user with a personal organisation `org_<user>`; `may_open` / `may_manage` decide who opens a session from its header (`owner`, `org_id`, `share`: owner, members or org, `members`); a header without owner is the local user `u_owner`'s. Used by every `sessions.*` method, `sessions.list` and recall across sessions.
- **`events.rs`:** `Event` (`v`, `id`, `session`, `seq`, `ts`, `kind` + the kind's fields; `author`: `{"user": <id>}` or `{"agent": <name>, "model": <model>}`, stamped by the chat pipeline, `sessions.put_messages` and the terminal agent),
  `NewEvent`, `EVENT_VERSION` (1). Kinds: `message`, `message.edited`, `message.retracted`,
  `tool_call`, `tool_result`, `approval`, `context_edit` (load, unload, compaction).
- **`store.rs`:** trait `EventStore` (the backend contract: `append`, `sync`, `read`,
  `read_shared`, `read_page`, `header`, `set_header`, `list_sessions`, blobs, `delete_session`),
  `JsonlStore` (built-in), `ReadLog`, `Page`, `SessionHeader`, `HeaderChange`, `SessionFilter`,
  `DeleteReport`, `SEGMENT_BYTES` (8 MiB), `BLOB_BYTES` (8 KiB).
- **`app_messages.rs`:** `KIND` (`app.message`), `DELETED`, `fold` (the App's messages as they
  stand), `changes` (the events that turn one list into another).
- **`backends/`:** `Backend` (what a database adapter provides), `Generic` (any `Backend` as an
  `EventStore`), `BlobStore`, `WithAssets`, `copy_session`, `block`; `sql::SqlBackend`,
  `document::DocumentBackend`, `plugin::PluginBackend` (+ `plugin::answer`, the reference answer
  of each plugin method), `objects::ObjectBlobs`, `mirror::Mirror`, `outbox::Outbox`,
  `config::{StorageConfig, StoreSpec, Rule, chain_for, set_route, route_of, sync_status, sync_now}`.
- **`mod.rs`:** also `all_sessions(project)` (headers across every configured store).
- **`external.rs`:** `MemStore`, `register_external`, `forget_external`, `is_external`,
  `mem_store`, `store_for(session)` (the store a session uses).
- **`transcript.rs`:** `ClientMessage`, `Logged`, `message_key`, `transcript`, `diff`,
  `Change`, `changes`, `change_events`.
- **`notes.rs`:** `Note`, `Extra`, `NoteStore` (`replace`, …), `KINDS` (`preference`, `fact`,
  `person`, `instruction`, `other`), `FACT_PREFIX`, `normalize_id`, `word_overlap`,
  `same_subject`, `similar`, `SIMILAR_WORDS` (1/3).
- **`vectors.rs`:** `VectorStore`, `model_key`, `text_hash`, `cosine`, `forget_model`.
- **`records.rs`:** `REDACTED`, `call_json`, `files_touched`, `redact`, `redact_call`.
- **Export Type:** Public Rust API of `cluaiz-agents`.
- **Dependencies:** `serde_json`, `zstd`, `sha2`, `chrono`, `cluaiz_core` (home folder).

## Files
- `store.rs`:
  - **Logic:** `JsonlStore` writes one JSON line per event to the session's current segment; at
    8 MiB the segment is closed and compressed with zstd (`events-0001.jsonl.zst`, …). A payload
    over 8 KiB (a long tool output) goes to a content-addressed blob and the event keeps its
    hash.
  - **Flow:** Every append is written and flushed when it happens; `sync`, at the end of a turn,
    asks the OS to put it on disk.
  - **Why:** Append-only plain files survive crashes and are readable by any tool; a line cut
    short by a crash is skipped and reported, the rest of the session stays readable.
  - **Pages:** `read_page(session, before_seq, limit)` reads the open segment first, then closed
    segments newest first, and stops once the page is full. Opening a long session costs the files
    near its end, not the whole log.
  - **Header:** `sessions/<session>/session.json` keeps the session id, title, `project_id`, created,
    updated and last seq. `set_header` changes it; `sync` refreshes updated and last seq once
    per turn (not per append). It is written through a temp file and a rename, so a crash keeps
    the old header whole. `list_sessions` reads only headers, newest first, optionally one
    project's sessions; a session without a header is not listed.
- `backends/`:
  - **Logic:** a store is chosen per session by `config/storage.json` (`backends/config.rs`): named
    stores, and a rule (primary, replicas, assets store, `never_remote`, `local_cache`) at three levels, the session's
    own, then its project's (from `memory/routes.json`, session id → project id), then the default.
    No file: everything stays in the files store, as before. Each database adapter is one
    `Backend`: SQL (`sqlx` with its generic driver: one code path for SQLite, Postgres, MySQL;
    tables `cluaiz_events` with key `(session_id, seq)` and unique `(session_id, id)`, `cluaiz_sessions`
    with `org_id` and `owner` columns, `cluaiz_blobs`; on Postgres both session tables have row level
    security: a database role other than the Engine's sees only the rows of the organisation named
    by `SET cluaiz.org_id`), document databases (MongoDB: one document per event, blobs in 8 MiB parts,
    because a document is capped at 16 MiB), store plugins (JSON-RPC 2.0 over HTTP, methods
    `store.*` listed in `plugin.rs`), object stores for blobs (`object_store`: local, S3-compatible,
    Google Cloud, Azure).
  - **Flow:** a remote primary sits behind an `Outbox`: an append is written to
    `memory/outbox/<store>/<session>/pending.jsonl` and sent by a background thread; while the store is
    down, reads answer "unavailable" at once for 15 s instead of waiting, and appends keep working.
    Replicas sit behind a `Mirror`: the primary takes every write; a background sender copies new
    events, their blobs and the header to each replica, using the replica's own last seq as its
    cursor, and compares every session every 5 minutes. `WithAssets` moves large fields to a separate
    blob store before the events reach the primary. Storage modes, all from the same rule: `local`
    (files primary), `mirror` (replicas), `remote` (a remote primary) and `remote_cache` (a remote
    primary with `local_cache: true`): `backends/cache.rs` keeps a files copy of a session while it is
    used, writes go to the remote store first and then to the copy with the same ids and seqs, and a
    session idle for `cache_idle_seconds` (default 1800) loses its copy once the remote store has
    every event; opening it again fills the copy from the remote store. Users, organisations and
    activity lines go to every database store of the default rule as records (`backends/records.rs`,
    `Backend::put_record`: `cluaiz_records`, kind `user` / `org` / `activity`, with `org_id`); a
    background thread sends what changed after each change and once a minute, with a per-store
    cursor in `memory/outbox/_records/`.
  - **Why:** any database without new Engine code per database (one adapter per protocol, a
    plugin for anything else), and one session in several stores at once.
- `app_messages.rs`:
  - **Logic:** the App's message objects as `app.message` events (a newer version has the same
    `msg_id`), deletions as `app.message.deleted`; `fold` gives each message's newest version in
    the order the messages first appeared.
  - **Why:** the session lives in one place for the Engine and the App; reactions, stars and edits are
    new events, nothing is rewritten.
- `events.rs`: the event shapes and the version number (bump it when a kind changes shape).
- `transcript.rs`:
  - **Logic:** The visible transcript from the events, and the events a request adds. Client
    messages are matched by position and key (the client's message `id`, else a hash of role and
    text): new → `message`, changed → `message.edited` (supersedes the old), no longer sent →
    `message.retracted`.
  - **Why:** Clients resend the whole conversation; nothing is deleted, so edits are history.
- `external.rs`:
  - **Logic:** `storage: "external"`: the App keeps the session, the Engine keeps it in RAM only
    (no event log, ledger or saved KV on disk). The App gets the events with each answer and
    sends the session back with `POST /v1/chat/{id}/import` after a restart.
- `notes.rs`:
  - **Logic:** `<CLUAIZ_HOME>/memory/notes/notes.jsonl` holds the current notes only; a change
    rewrites the file. A note is `proposed` (the model's `remember`, waiting for the user),
    `confirmed` or `active`; scope is one session, a workspace, or every session.
  - **Flow:** A newer note replaces an older one only when the model or the user names the older
    one (`NoteStore::replace`); `similar` finds notes that may be about the same subject (word
    overlap ≥ 1/3) so they can be shown first. With `history_days`, replaced or forgotten notes
    stay as `superseded` / `invalidated` for that many days, never shown to the model.
  - **Why:** Nothing is replaced by guessing.
- `vectors.rs`:
  - **Logic:** One file per embedding model (`memory/vectors/<model>.json`), read into RAM on
    first use; a vector is keyed by note id (or `fact:<path>`) and the hash of the text it was
    made from. A note is embedded when new or changed, never again per message.
  - **Flow:** `model_key` includes the model file's size, so a new file of the same model gets
    its own vectors; `forget_model` deletes them when the model is removed.
- `records.rs`:
  - **Logic:** What a tool call touched (`files_touched`) and the call with secrets replaced by
    `[redacted]` before it is logged.

## Failure and recovery
- **Crash mid-write:** the cut line is skipped and reported on the next read
  (`ReadLog`); later events are kept.
- **Disk full / write error:** the append fails and the error goes up to the caller; the session
  answer is not lost, only its log line.
- **Corrupt notes file:** the notes that parse are read; a change rewrites the file whole.
- **Embedding model removed or changed:** its vector file is dropped; notes fall back to word
  matching (`api/src/handlers/chat/semantic.rs`).
- **Temporary sessions (`temporary_chat`):** nothing is logged.
- **Remote primary down:** new events wait in the outbox (on disk) and are sent when it is back;
  a session never written on this machine while the store is down cannot be numbered, and that
  append fails with a clear error. Reads fail fast with "not reachable now".
- **Session deleted while the outbox sends it:** each delete is counted per session; a send that
  read the queue before the delete removes what it sent and leaves the new queue for the next pass,
  and its failure does not mark the store down. Before this, a stale send could fail and make reads
  answer "not reachable now" for a while (`test_outbox_store_conformance` failed in about 2 of 5
  full runs; after the fix 5 of 5 passed).
- **Remote store down with `remote_cache`:** the copy stays while events wait in the outbox and is
  removed only after the store has them all.
- **Replica down:** it falls behind (`storage.sync_status` shows sessions and events behind) and
  catches up on the next pass; nothing is lost.
- **A store cannot be opened at start:** the session's calls fail with "session store not available"
  and the reason; other sessions keep working.
- **Deleting a session (`sessions.delete`):** its log, segments, ledger and everything derived from it
  go; `DeleteReport` says what was removed.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| An organisation marked by `orgs.delete` is removed by a server job (at start, then hourly) once its own `deleting_after` has passed: its sessions first (the `sessions.delete` path), then its folder; users stay (`directory::orgs_due`, `remove_org`, run 98) | the date comes from the org's `delete_after_days` setting (default 30), never a constant; a failed session keeps the org for the next check | removing at the `orgs.delete` call (no time to undo) |
| Users, organisations and sessions are separate lists; a session names its org and owner in its header | the owner's rule (2026-12-03): deleting an organisation must not delete everything in one step, and one user's sessions never reach another; sessions nested inside an org folder (one delete removes all) |
| Append-only JSON-lines files | they survive crashes and any tool can read them; a line cut by a crash is skipped and reported (test below) | a database |
| Edits and deletions are new events, nothing is removed | clients resend the whole conversation; history keeps what changed | rewrite the log |
| Notes proposed by the model wait for the user | nothing is stored about the user by guessing (`test_proposals_wait_for_the_user`) | store at once |
| A session list reads headers, pages read from the end | opening or listing sessions must not cost the whole log (`test_full_segments_are_compressed_and_still_read` pages across segments) | read the whole log and cut it |
| A client may give an event its own id (`NewEvent::with_id`); a repeat of that id is skipped | a retry after a network drop must not store a message twice (`test_a_retry_after_a_restart_is_stored_once`); the store remembers the ids of the open segment plus 10,000 more per session, so the check does not grow with the session | look up every id in the whole log |
| `put_events` copies events with their id and seq; seqs at or below the last are skipped, a gap is refused | replicas and imports can send the same copy twice without harm, and a lost event is noticed instead of renumbered | renumber copied events |
| The first append after a restart reads only the end of the log | the next seq and recent ids come from the open segment (or the newest closed one), so append time does not grow with the session | read the whole log once |
| Database adapters implement a small `Backend`; `Generic` adds seq numbers, client ids and blobs once | a new database is one small adapter, and every adapter passes the same `conformance` test | a full `EventStore` per database |
| One SQL adapter over `sqlx`'s generic driver | SQLite, Postgres and MySQL with the same queries; only placeholders and three column types differ | one adapter per SQL database |
| A remote primary always gets an outbox | a network drop must not block or lose a message (`test_messages_wait_in_the_outbox_while_the_remote_is_down`; live with Postgres stopped, below) | write straight to the network |
| A replica's own last seq is its cursor | nothing else to save or repair; a replica that was down catches up (`test_one_session_in_three_replicas_and_a_late_one_catches_up`) | a cursor file per replica |
| The App's messages are events in the session's log | one place for the session; the old App file copy rewrote the whole session on every message | a second store for the App |
| Pages read the open segment backwards in 256 KiB chunks | opening the last page costs the same at 1,000 and 1,000,000 events (`test_a_million_events_open_and_append_stay_flat`: 21 ms and 39 ms) | parse the whole open segment (1 s at 8 MiB in a debug build) |
| One folder per session: log, header, ledger, `blobs/`, `kv/` (saved KV), `checkpoints/` (agent) | the owner's rule (2026-12-03): nothing of a session scattered across `memory/blobs`, `kv_cache/sessions` and `sessions/`; deleting a session deletes its folder (run 91: `sessions.delete` removed log, ledger and 70 MB of KV) | shared content-addressed blobs (the same file in two sessions is stored twice now) |
| Header refreshed in `sync`, not in `append` | one small write per turn instead of one per event | rewrite it on every append |
| Secrets are redacted before an event is written | the log must not keep keys (`test_secrets_are_redacted`) | redact on read |

## Tested

`remote_cache` and the organisation columns through the Engine (2026-12-03, isolated home, port
8011, Postgres 16 in WSL, `cache_idle_seconds` 4, `test/cloud/runs/2026-12-03-run95-storage-modes/`):
12 checks, 0 failed: the copy exists while the session is used, events and `org_id`/`owner` are in
Postgres, the copy goes after the session is idle, reading it again brings it back from Postgres,
with Postgres stopped the copy stays while an event waits in the outbox, the event reaches Postgres
once it is back and then the copy goes; a second database role sees the session only with
`SET cluaiz.org_id = 'org_u_owner'`, nothing for another organisation and no events without one.
Records (`test/cloud/runs/2026-12-03-run95-storage-modes/scripts/e2e_records.py`, Postgres primary):
7 checks, 0 failed: the user, an organisation and a `session_deleted` activity line reach
`cluaiz_records`, `storage.sync_status` lists the store, an organisation made while Postgres was
stopped arrives after it starts, and a second role sees only its organisation's records.
`cargo test -p cluaiz-agents --lib memory::` with `CLUAIZ_TEST_POSTGRES_URL` and `CLUAIZ_TEST_MYSQL_URL`
(MariaDB 10.11) set: 44 passed, 1 ignored. When the servers run in WSL, keep a WSL process running
during the test (`wsl -- sleep 300`): WSL stops an idle distro, and the client then fails with
`expected to read 4 bytes, got 0 bytes at EOF`.

41 tests in `memory::` (`cargo test -p cluaiz-agents --lib memory::`, 41 passed, 1 ignored on 2026-12-03, Windows 11). The same
`conformance` test runs on every store: files, RAM, `Generic` over RAM, SQLite, a store plugin over
HTTP (with its token checked), the outbox and the mirror. Against real servers (WSL Ubuntu 24.04,
Postgres 16 and MariaDB, 2026-12-03):
`CLUAIZ_TEST_POSTGRES_URL=postgres://… CLUAIZ_TEST_MYSQL_URL=mysql://… cargo test -p cluaiz-agents --lib memory::backends::sql -- --nocapture`
printed "conformance passed" for both. MongoDB (`CLUAIZ_TEST_MONGODB_URL`) and S3
(`CLUAIZ_TEST_S3_URL`, …) have the same tests, not run yet (no server on this machine).
Scale: `cargo test -p cluaiz-agents --lib memory::store::scale -- --ignored --nocapture` (1,000,000
events; debug build): last page 21 ms at 1,000 events and 39 ms at 1,000,000; first append after a
restart 25 ms and 19 ms. The first append that closes a full 8 MiB segment compresses it (about 1 s
in a debug build, once per segment). Through the Engine (isolated home, port 8011): the storage
end-to-end script (`test/cloud/runs/2026-12-03-run90-storage-projects-e2e/`) passed every check, including
Postgres stopped and started again under a running session. Among the tests: `test_jsonl_store_conformance` (now also pages and headers), `test_sync_keeps_the_header_current`, `test_a_retry_after_a_restart_is_stored_once`, `test_mem_store_conformance`,
`test_a_line_cut_by_a_crash_is_skipped_and_reported`, `test_full_segments_are_compressed_and_still_read`,
`test_an_old_log_file_reads_and_is_cleaned_on_the_next_write`, `test_new_edited_and_retracted_messages`,
`test_changes_from_events_match_diff`, `test_proposals_wait_for_the_user`,
`test_a_named_replacement_takes_over_and_the_old_note_leaves`, `test_notes_of_an_app_user_stay_theirs`,
`test_secrets_are_redacted`, `test_reserved_fields_cannot_overwrite_the_event`,
`vectors_are_kept_per_text_and_dropped_with_their_model`. Part of `cargo test -p cluaiz-agents`: 161 passed, 1 ignored on 2026-11-21 (Windows 11).

Long-session memory through the Engine: `test/context-runtime/memory_suite.py` and `memory_journeys.py`
(results from October 2026, not rerun since).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| MongoDB and S3 against real servers | the adapters pass the contract only in code review and compile so far | a MongoDB and a MinIO server |
| Rerun the memory journeys on the current Engine | their results predate later memory changes | a recorded run |
