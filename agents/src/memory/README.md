<!-- name: agents/src/memory
description: The Engine's storage layer: chats, agents, users, organisations, activity, notes and embeddings, kept in plain files or in the databases the user configures. -->

# Memory: everything the Engine saves (`agents/src/memory/`)

This folder is the Engine's storage layer. Every chat, every agent run, every user and
organisation, the activity log, notes and embeddings are saved and read here. The API chat, the CEP `sessions.*`, `agents.*`, `users.*`, `orgs.*`, `activity.*` and `notes.*`
methods, and the terminal agent all go through it.

By default everything is plain files under `<CLUAIZ_HOME>/memory/`. A user can send it to SQLite,
Postgres, MySQL, MongoDB or a store plugin instead, with the same code paths (see
[Where data is written](#where-data-is-written)).

![Everything under memory/: sessions (with their vectors), users, orgs, activity, notes, memory sessions, outbox, routes.json; written to plain files or a configured database](../../../docs/assets/engine/memory-map.png)

## Backend record contract

SQL, MongoDB and store plugins expose `put_record(kind, id, org_id, body)`,
`records(kind)`, `record(kind, id)` and `delete_record(kind, id)` on the existing
`Backend` trait. A single read returns the stored body string or `None` when absent.
Delete is idempotent and addresses only the supplied kind and id. Bodies are kept
unchanged, so the record owner decides whether they contain JSON or text. These
methods do not change which store an owner reads; primary routing is a separate step.

SQL binds kind and id as values. MongoDB uses the same record key as its existing
replace operation. Plugins use `store.record {kind, id}` (body string or JSON null)
and `store.delete_record {kind, id}` (JSON true, also when absent). False or malformed
delete acknowledgements are errors. `backends/plugin.rs::answer` is the reference
server implementation. A plugin must implement these methods; there is no fallback.
Object storage remains a blob-only assets store and cannot be a primary record store.

The shared record contract tests create, read, edit, list and delete records, preserve
a different kind with the same id, exercise missing ids and an SQL-like literal id.
Run `cargo test -p cluaiz-agents --lib test_record_crud -- --nocapture` for RAM, SQLite
and the HTTP plugin fixture. The existing server SQL and MongoDB conformance tests
also call this contract when their test database URLs are supplied. Server test
execution and primary routing are not established by the local contract tests.

## Session event append coordination

`Backend::append_atomic` lets a database allocate sequences, check existing ids
and insert the prepared events in one transaction. Other backends retain their
existing optimistic path. Event ids/timestamps stay stable across retries, and
numbering is shared. Bounded retries include random jitter as a backup.

SQL implements this in `backends/sql_append.rs`: SQLite uses BEGIN IMMEDIATE;
Postgres takes a transaction-scoped session advisory lock with READ COMMITTED;
MySQL takes GET_LOCK before beginning its transaction, then releases it after
commit. Error/cancellation closes a MySQL connection that might retain a lock.
Explicit event imports take the same write lock and preserve supplied sequences.
No lock table, record kind, queue or storage configuration is added.

Run128 passed the exact SQLite two-writer release test 50 consecutive times;
three whole-crate rounds each passed 287 library and 11 integration tests.

## Record operations in the existing outbox

`EventStore` exposes the database record primitives through `Generic` and `Lazy`.
Stores without record support return an explicit error. The existing `Outbox` stores
put/delete operations in its own `pending.jsonl` format under the reserved internal
`_record_operations` session. It uses the same durable writer, locks, retry thread,
flush and status counters as session events; there is no second queue or sender.
Record queue identifiers, including case variants, are refused by chat/session methods.
Record operation payloads remain inline, including long text bodies, and never enter
the remote chat event log. Replay keeps put/delete order; a retry is idempotent.
Two programs on one home, such as the server and a command, share a queue. Each takes a file lock
under `<store>/locks/` while it changes the queue, follows the position the other one wrote, and only one
sends at a time, so an older value of a record never lands after a newer one. The system frees the lock when
a program ends. Every new content is written to a file with the process id in its name (`part_of`) before it
takes the old one's place. Without this, one program renamed the other's file away and its write failed, and
the later of two queue writes dropped the earlier one's record. Not taken: one queue for each program, because
the order of two values of one record would be lost.
Test: `two_programs_on_one_home_lose_no_record_and_no_event`.
Directory-level queue locks serialize senders across reopened outbox handles. Local
enqueue does not hold a network-send lock. Cached sequence state advances after the
durable pending write, before fallible metadata writes. Chat appends do the same:
the session marker is written before the queue, and a failed `seq` file write after
the queue write is only logged, so the caller gets success and a retry with the same
event id is skipped (`test_a_queued_message_is_kept_once_when_its_position_file_fails`,
which failed before this order and passes after it).
Record reads flush pending operations first and then read the remote store. A failed
flush is an error, not an empty result. An unseen record queue starts locally even
when the remote database cannot be reached; chat sequence rules are unchanged.

The record layer serializes each mutation across its primary and replica destinations.
It resolves session/project/default rules, writes the primary then
replicas and reads the current primary. `config::record_store` reuses the existing
store/outbox instance. Files use `JsonlStore` record files, keyed by hashes so record
ids cannot escape their folder. Bodies carry an envelope with id, org_id and text;
there is no old-format reader. `get_for_org` and `list_for_org` filter before returning
bodies. Unscoped reads are internal operations for trusted owners and copy jobs.

Record mutations visit the primary before replicas. If a replica operation fails
after the primary write succeeds, the caller receives that error and the primary
remains written. Earlier successful destinations are not rolled back. Callers can
retry the same put or delete; these operations replace by id or delete idempotently.

Users and organisations read their current primary, including membership, active
organisation and deletion scans. Database read or decode errors propagate without
falling back to stale files; session role checks deny access on an organisation
lookup error. Their writes still precede the local file write. Activity writes its
record after its local log. Its day, month, overview and usage reads use primary
records, sorted by timestamp and id. Rebuild derives local total caches from those
records; database failures or invalid timestamps fail without reading stale files.
Usage fetches database records once per query. Notes use the primary store as
described below. Agent definitions use their parent scope's primary. Project owners retain native
files and read their configured database first when it is primary. The old one-way sender and its separate
cursor/status are removed; storage sync now reports the existing outboxes only.
Rerun: `cargo test -p cluaiz-agents --lib memory::backends::outbox::`.

The 2026-12-08 local memory suite ran 78 tests: 77 passed, none failed, and the
existing scale test was ignored. Setup, coverage and the live-database limits are
recorded in [Memory and storage, run 120](../../../test/benchmarks/memory-and-storage.md#run-120-2026-12-08-record-layer-and-outbox).

The primary-read suite on 2026-12-08 ran 80 memory tests: 79 passed, none failed,
and the existing scale test was ignored. Two isolated homes sharing SQLite covered
profile and membership reads, deletion, activity totals, malformed records and
unavailable primaries. See [run 121](../../../test/benchmarks/memory-and-storage.md#run-121-2026-12-08-directory-and-activity-primary-reads)
for delivery boundaries, the command and the cases not exercised.

## Records of a later version

A later version may add fields to a record. Session headers, users, organisations (also their settings and members),
projects, notes and artifact records keep the fields this version does not know when they are changed and written
again (`cluaiz_core::later`), in every store. No API answer shows them. `test_saved_data.rs` changes each record in
files, SQLite and, when `CLUAIZ_TEST_SAVED_POSTGRES_URL` and `CLUAIZ_TEST_SAVED_MONGODB_URL` are set, in Postgres
and MongoDB (database `cluaiz`):
`cargo test -p cluaiz-agents --lib saved_data -- --nocapture`.

## Notes in the primary store

`NoteStore` reads individual `note` records when a database is primary. Files
primary keeps the existing `notes.jsonl` and `notes.seq` behaviour. Changed notes
go through the same record layer to the primary and replicas; pruning history
deletes the corresponding records. Changing primary does not import an old note
file. The explicit storage-copy step owns moving existing data.

### Whole-store copy of records

`backends/copy_records.rs` is what `storage.copy` (without `session_ids`) and
`storage.switch_primary` run after the sessions. Between two database stores every kind in
`records::KINDS` is copied as envelopes with `copy_kind`. When one side is `files`, the
record kinds (user, user_picture, user_banner, user_assistant, org, team, org_rules, org_logo, org_banner, activity, note, note_sequence, agent,
project, prompt) go through their `native_records` / `native_snapshot` and `merge_native`
functions. Prompt overrides are `prompts/<id>.md` plus `prompts/history/<id>/<stamp>.md` in the
home (`cluaiz_core::prompts::Store::native_records` / `merge_native`); copying another organisation's prompts to this home stops the copy, and a history stamp must be letters, digits, `.` or `_`.
For files-to-database copies, `workspace/record_copy.rs` snapshots project facts from registered
projects and the default and selected workspaces. It keeps the private project-folder marker so
linked-project facts retain their location. The installed Automation extension supplies definitions
and saved state from the same project scopes. Run events and headers copy as sessions. Sessionless activity uses the local user and personal organisation, including on reads of lines missing those fields.
Database restores require a matching local registration for linked folders. They write facts under the private project home or working tree according to
the saved location. Automation restores definitions under the project and state under the
automation session. A missing handler or invalid destination prevents a primary switch. Before a switch, the source and destination outboxes
are flushed, including nested agent and run queues left by an earlier process. Malformed complete event lines stop delivery so the operator can recover the queue. A failed flush stops the switch. Every other
writer must be stopped during the copy, as for `copy_kind`; a failed kind does not roll back
the kinds before it. Test: `memory::backends::copy_records::tests` (files to SQLite, SQLite to
SQLite, SQLite back to files with an edit, both-files and unknown-store refusals; a prompt
override with one history entry to SQLite and back after a reset). Live check
on port 8011: one note made with `notes.create` arrived with `storage.copy` from `files` to a
SQLite store (`note: 1, note_sequence: 1`).

Both database and native-file copies keep the larger note counter. The `note_sequence`
record `highest` preserves the highest issued number after
the last note is deleted. It is written before note changes and uses their
existing outbox. Database mode reads it instead of a local sequence file. Notes
retain their application user and existing scope filters; their record organisation
is that user's personal organisation (the local owner's when no user is named).
Proposals, confirmation, pinning, history and movement to project facts use the
existing note state transitions.

Mutations remain single-writer read/modify/write operations. The Backend record
contract has no cross-process atomic increment or multi-record transaction. The
two-home test uses sequential writers and waits for delivery before the next
process reads. It does not establish concurrent Engine writes or atomic note
updates. Earlier record operations can remain written after a later failure,
following the documented primary/replica partial-write behaviour.
Changed live/proposed notes are queued before dead versions or deletions. The
replacement is saved before its original is retired.
SQLite trigger failures cover replacement and proposal confirmation; removing the
trigger and reopening the configured stores lets the existing outbox finish.

Note reads return `Result`. CEP returns `notes_unavailable`, chat preparation
returns a store error, note tools report failures, and embedding search propagates
the error. Those paths do not fall back to stale local notes in database mode.
Rerun: `cargo test -p cluaiz-agents --lib memory::notes:: -- --nocapture --test-threads=1`.
The local suite reported 8 note tests passed and 81 memory tests passed, with the
existing scale test ignored. Setup, raw output and test limits are in
[run 122](../../../test/benchmarks/memory-and-storage.md#run-122-2026-12-08-notes-primary).

### Native files and replicas

With builtin files primary, notes read `notes.jsonl`, not the generic files record
store. A second generic note copy was unused by that read path. Notes and agent
definitions now use `put_native` / `delete_native`, which skip that primary's
generic record copy while preserving every configured replica. Notes queue replica
changes before replacing their native file, so failed enqueue leaves the previous
state available for retry, including deletions. Agent saves always resend their
definition on retry. No old duplicate records are imported or removed.
`note_sequence` goes to replicas but the native primary keeps `notes.seq`.

Project facts use `put_native_with_hint`. The record keeps the Markdown body as it is
and adds `"native":{"project_home":true|false}`. The flag says whether the fact lives
in the private project folder under `CLUAIZ_HOME` or in the linked repository's
`.agents/memory`. The old file path was not kept, because it is wrong on another
computer. A missing or non-boolean flag stops reads and writes with an error, so a
private fact is never written into the public repository by a guess. Records saved
before this flag existed need it added once by hand. Before the record is written,
`write` creates the fact folder, because a new computer has the record but not yet
the private folder. Test: `workspace::memory::location_tests` (create on home A,
edit and forget on home B, five broken flags, a foreign organisation, an unknown home).

## Agent definitions in the primary store

An `agent` record uses its full agent-session id, such as
`s_parent/agents/worker/agents/child`, and the rendered `AGENT.md` text as its body.
This preserves instructions along with YAML fields. Existing root-session and
project rules choose its primary; records carry the root session's organisation.
Database reads use that organisation and the requested session prefix. Lists return
direct children only and query the relevant primary without opening unrelated
session primaries. Malformed text or a name that differs from the record id is an
error. A database read never falls back to an old local `AGENT.md`.
When a record destination is required, the expanded id must fit the existing
255-byte store contract; save checks this before writing a native file. Native
files without record destinations keep their existing path support; deleting
their definition tree requires no generic record operation.

Builtin files primary keeps the existing `AGENT.md` layout; database primary keeps
the definition only as a record. Replicas receive the same rendered definition.
Definition reads return `Result` through CEP and the chat agent tool. The existing
session access gates still apply. The session deletion path calls `delete_tree`
before its existing conversation and folder cleanup, removing descendant
definition records and the deleted agent's own definition. Cleanup is fallible;
an error can leave earlier deletions applied, as with other record mutations.

Rerun: `cargo test -p cluaiz-agents --lib memory::agents:: -- --nocapture --test-threads=1`.
The 2026-12-08 run passed 3 focused tests and 83 memory tests, with one existing
ignored scale test. Two-home SQLite definitions, native duplicate avoidance,
replicas and failed-enqueue retry are detailed in
[run 123](../../../test/benchmarks/memory-and-storage.md#run-123-2026-12-08-agent-definitions-and-native-records).

## The folder tree on disk

```text
<CLUAIZ_HOME>/memory/
  sessions/                        every chat and every agent conversation
    <chat-id>/                     one chat = one folder; deleting the chat deletes the folder
      session.json                 header: id, title, owner, org_id, project_id, created, updated, last_seq
      events.jsonl                 the open log: one JSON line per message or tool step (append-only)
      events-0001.jsonl.zst        closed logs: each 8 MB of log, compressed (appear in long chats)
      ledger.jsonl                 what the Engine added to each turn (tool hints, tool steps), append-only
      blobs/<sha256>               payloads over 8 KB (long tool output, attachments)
      kv/memory.kv, memory.json    saved KV cache of the model, so the next turn does not recompute
      checkpoints/                 file checkpoints of a terminal agent run
      agents/
        <agent>/                   an agent of this chat
          AGENT.md                 name, description, model, tools; the text after it is the prompt
          session.json, events.jsonl, ledger.jsonl, kv/    its own conversation, same files as a chat
          agents/<child>/          an agent of that agent (nested), same files again
  users/<user-id>/user.json        one user
  users/<user-id>/picture.webp     their picture, and banner.webp (or .png, .jpg: the type that was sent)
  users/<user-id>/assistant.json   the settings of their Assistant
  orgs/<org-id>/org.json           one organisation: its users with their roles, and its settings (+ logo.webp, banner.webp)
  orgs/<org-id>/activity/          what was done in it, in the form of `activity/` below
  activity/<yyyy-mm>/<date>.jsonl  one line per action in Personal; month.json and overview.json are totals
  notes/notes.jsonl                facts and preferences that outlive a chat
  sessions/memory_notes/           notes as items with their vectors (a memory session, not listed)
  sessions/memory_project_<hash>/  one project's facts and files with their vectors
  outbox/<store>/<session>/        events waiting for a remote database
  app_index/<session>.json          App message ids, hashes and the seq they cover (a cache; rebuilt from the log)
  file_index/<hash of the id>.json  names and hashes of the files the user sent in a chat (a cache; rebuilt from the log)
  routes.json                      session id -> project id
```

The work folders of organisations are beside `memory/`: see [Organisations and teams](#organisations-and-teams).

A chat's id is made by the Engine (`new_session_id_in()`, CEP `sessions.create`): `s_20261204_101500_k3p9`
is where it was made, its start time and four random letters or digits. `s` is a chat of Personal, `ps` one in a
project, `as` one with the Assistant. In an organisation there is an `o` before it: `os`, `ops`, `oas`, and `ots`
for a chat made for a team. An automation has `auto_` or `oauto_`. The id never changes, also when the chat is
moved or shared later: what it belongs to now is in `session.json`, and no right is ever taken from the letters.
Chats made before 0.5.0 keep `s_`. Agent sessions keep their path ids
(`<chat-id>/agents/<name>`, made by `agents.set`). Every other way in refuses an id the Engine did not
make, before anything is written: a chat request answers 404 `session_not_found` (also with
`storage: "external"`; a temporary chat or `storage: "none"` keeps nothing and is not checked), and
every `sessions.*` / `agents.*` / `notes.*` call that names a session answers CEP `session_not_found`
(-32004) through `gate` (`api/src/cep/methods/sessions.rs`). A session exists when it has a header or
events. Run 102: 15 checks, 0 failed (`test/cloud/runs/2026-12-04-run102-run101-fixes/results/item3_session_ids.out`).

Users, organisations and sessions are separate lists. A session names its owner and organisation in
`session.json`, so deleting an organisation never removes everything in one step, and one user's
sessions never reach another user.

**Who made it** has one name, `made_by` (a user's id): a note, a version of an artifact, the settings of an
automation, a run (who started it) and a line of usage. A message names its writer in `author.user`, also in
a chat of several people. In usage, `user` and `org` stay the ones the line counts for, and `made_by` is
there only when somebody else asked. Missing means "not known"; it is never guessed.

**Whose a note is** (`Note::role`): a note of a chat is for those who may open the chat; every other note, and
one whose chat is not there, is of its `made_by`. A note that names nobody is the machine's own user's. The
same function decides for `notes.*`, for what goes into a prompt and for the search by meaning. A note's
`user` (a person of an app) divides the notes of one key further; it opens nothing to another key.

**An organisation that is removed** gives every project back to the Personal of the project's owner
(`workspace/org_end.rs`), before its other sessions go. Notes and facts of the project's memory, automations
and runs go with it; a chat in it goes to the Personal of the chat's own owner and is no longer shared with
the organisation. The project's record is written last, so a stop on the way is made good by the next
check. No file of a project is changed.

## Organisations and teams

An organisation works like the account of a person: it has its own folder, and a chat in it gets what is in that
folder and nothing of Personal.

```text
<CLUAIZ_HOME>/
  CLUAIZ.md                         the main file of Personal
  workspace/                        Personal's projects, .agents/ and .artifact/
  organisations/<org-id>/
    CLUAIZ.md                       the main file of the organisation
    .agents/                        AGENTS.md, rules/, skills/, agents/, automations/, memory/: for everybody in it
    teams/<team-id>/team.json       name, task, lead, users and projects of a team; beside it the team's own .agents/
    users/<user-id>/.agents/        what one user has in this organisation; nobody else reads it
    projects/<project-id>/          its projects
    .artifact/<artifact-id>/        what the AI made in it
```

| Decision | Why | Not taken |
|---|---|---|
| Ids name the folders and every reference (organisation, user, team, project, agent, chat, artifact); names are text inside the record | a new name moves no folder and breaks no reference, and two things may have one name | ids made from names, as up to 0.4.0. Ids and folders of that time stay as they are and keep working |
| Rules, skills and automations are known by their file name | a person writes `/gst` or reads the name in a list, and nothing else refers to them across folders | ids for these too |
| `team.json` alone says who is in a team and which projects it works on | one place to change; a project that also named its teams could disagree with it | a list in the organisation, in the project and in the team |
| Which teams somebody is in comes from a list in memory, made from the team files when an organisation is read | no second file that can be old | an index file |
| `team.json`, `org.json` and `project.json` are closed for file tools and for the AI | who could write them could give themselves projects | trust in the roles of the folder |
| The notes of a team that is deleted are given to the organisation when the caller says so, and they are moved before anything is deleted (`workspace::memory::hand_over`) | notes cannot be written again; rules and skills can be copied before | deleting everything at once |
| Somebody who leaves keeps their folder in the organisation for its `delete_after_days` (30 by default), closed, with `left.json` in it; coming back opens it again, and after the days it is deleted (`remove_left`, once an hour) | leaving is often a mistake or a pause, and what is private must not stay for ever | deleting at once; handing it to the admins |
| `joined` of the user says which organisations they came into themselves | anybody can add anybody to an organisation of their own | showing a picture to everybody who adds somebody |

What a chat reads, the nearest first: the user's own folder, the teams the chat or its project is for, the
organisation, then its `CLUAIZ.md`. Who may open and change a folder: everybody in the organisation reads its
`.agents/` and its admins change it; a team's are for its users, and a viewer only reads; the user's own are
theirs. A chat in no project works in its team's folder, else in the user's own.

`make_homes` runs at the start of the Engine and makes what is missing. It writes over nothing. The instructions
of an organisation of 0.4.0 (`memory/orgs/<id>/AGENTS.md`) are copied into the new `.agents/`; its projects,
artifacts and chats stay where they are.

Tests: `teams_contract`, `members_contract`, `profile_contract` in `api/tests/`, and `directory::` and
`workspace::` of this crate.

## The lock of a user

A user has one PIN (4 to 12 digits) or one pattern (4 to 9 of nine dots) for everything they lock: a chat, a
project, an organisation, and the App. `lock.rs` keeps it, `lock.*` of CEP sets it.

```text
<CLUAIZ_HOME>/config/locks.json     per user: the kind, the hash of the PIN, the hash of the recovery code, wrong
                                    tries, the settings; and what is locked, by whom, since when
```

| Decision | Why | Not taken |
|---|---|---|
| The lock is asked inside `directory::access` and `Project::role` | the API, the AI tools, the automations, the search, the file index and the sandbox ask these two already, so none of them can forget it | a check in each method |
| A locked chat or project is closed to everybody, and to its owner until the PIN was given | who shares a chat and locks it wants it closed | closing it only for the owner |
| An organisation is locked for one user alone; while its owner has it locked, nobody else renames or deletes it | the others have to go on working | closing it for everybody in it |
| What is open now is only in memory and ends after `open_minutes` without use (15, each user chooses 1 to 1440) | a start of the Engine locks everything again, and nobody has to remember to close | a saved state |
| Argon2id for the PIN and the recovery code; the fifth wrong try waits 30 s, then 1, 5, 15 and 60 minutes, for the PIN and the code together | four digits are 10,000 tries: the waits make the difference, and they stay over a start of the Engine because they are in the file | a wait in memory only |
| A recovery code is shown once and gives a new PIN; after its use there is a new one | the Engine runs without an account or a mail address to ask | a master key, security questions |
| A closed chat or project stands in the lists with `locked`, `locked_by` and no name; the chats of a closed project or organisation are not named | the App can show that it is there and ask for the PIN | hiding it: it looks deleted |
| The lock does not encrypt | other users, programs and AI tools are kept out by the Engine; who can read the disk of the machine can read the files | encryption with four digits, which is tried out in seconds |
| None of `lock.*` is offered as an MCP tool, and `locks.json` and the folders of closed things are sealed for file tools and for the sandbox | an AI tool must not ask for the PIN or change the file | trust in the prompt |

Facts remembered from a chat before it was locked stay in the user's memory. An automation of a locked project does
not run until the project is open. While `locks.json` cannot be read, what was known before counts, nothing is opened
and the file is not written over; an Engine that starts with such a file knows of no lock and says so in its log.

Tests: `memory::lock` in this crate (the forms, the waits, the recovery code, a file that cannot be read) and
`api/tests/lock_contract.rs` (a chat, a project and an organisation through every door: `cargo test -p cluaiz-api
--test lock_contract`).

## How a message is saved

![A chat request is compared with the log (new, edited, retracted), secrets are redacted, and events are appended; large payloads go to blobs; KV and ledger sit in the same chat folder](../../../docs/assets/engine/memory-store.png)

1. A client sends the whole conversation (as OpenAI-style APIs do).
2. `transcript.rs` compares it with the log: a new message becomes `message`, a changed one
   `message.edited`, a missing one `message.retracted`. Nothing is deleted; an edit is history.
3. `records.rs` replaces secrets with `[redacted]`.
4. `store.rs` appends one line per event to `events.jsonl`, with a number (`seq`) and an `author`:
   `{"user": "u_owner"}` or `{"agent": "main", "model": "qwen3-4b"}`.
5. Tool steps are logged too (`tool_call`, `tool_result`), and an agent call as `agent.asked` /
   `agent.answered`. At the end of the turn `sync` puts it on disk and updates `session.json`.

Example: the demo chat `s_demo_20261204` (2026-12-04, Qwen3 4B, three turns) has 21 events. Each turn
holds the user's message, `agent.asked` and `agent.answered` (researcher or poet), `tool_call`,
`tool_result` and the main model's answer.

## Agents inside a chat

![One chat folder with session.json, events.jsonl, ledger.jsonl, kv/; agents/poet and agents/researcher each with AGENT.md and the same files; agents/researcher/agents/checker nested](../../../docs/assets/engine/session-folder.png)

An agent is a folder in the chat: `agents/<name>/AGENT.md` plus its own conversation with the same
files as the chat. It is a session of kind `agent` with a `parent`, so every session feature (log,
pages, KV, delete) works for it without extra code. An agent can have agents (`researcher/checker`),
and the same rule repeats at every level.

How it is called: the main model uses the `agent_run` tool, or a client calls CEP `agents.run`. An
agent without its own model runs on the model that asked (so the main model is not unloaded in the
middle of its turn). Deleting the chat deletes its agents with it.

## Long chats: what happens at the extreme

![A new message goes to events.jsonl; at 8 MB it is closed and compressed and a new file starts; opening reads only the end; the model sees what the context planner picks](../../../docs/assets/engine/long-session.png)

A chat or agent never "fills up", and a second session is never made. Example: one chat used for two
years, a million messages, 50 agents, some nested.

| Situation | What happens | Proof |
|---|---|---|
| The log reaches 8 MB | it is closed and compressed to `events-0001.jsonl.zst` (then `0002`, ...); a new empty `events.jsonl` starts; same id, same folder | `SEGMENT_BYTES`, `test_full_segments_are_compressed_and_still_read` |
| Opening the chat | only the end of the log is read: 21 ms at 1,000 events, 39 ms at 1,000,000 | `test_a_million_events_open_and_append_stay_flat` (debug build) |
| Writing the next message | the next number comes from the open file only; 25 ms and 19 ms after a restart | same test |
| Scrolling up | older pages come from older files; one read returns at most 5,000 events | `read_page`, CEP `sessions.page` (default 100, at most 5,000) |
| A retry after a network drop | the same event id is stored once; ids of the open file plus 10,000 more are kept | `test_a_retry_after_a_restart_is_stored_once` |
| An agent does a lot of work | only its own folder grows, with its own closed files | same store code for every session |
| Many chats with saved KV | all saved KV together stays under 5 GB and 30 days by default (settings `kv.max_disk_gb`, `kv.max_age_days`); least used goes first; the log is never removed | `engine/runtime/src/session_kv.rs` `enforce_limits` |
| More messages than the model's context | the log keeps everything; what the model sees is chosen by the context planner (`api/src/handlers/chat/context_plan.rs`): old tool results are compacted, oldest turns dropped only when nothing else fits | `api/src/handlers/chat/README.md` |
| The disk is full | the append fails with an error to the caller; earlier events stay readable | Failure and recovery below |

There is no fixed maximum per chat; the limit is the disk.

## Where data is written

The store for each session comes from `config/storage.json`. No file means plain files, as above.

| Mode | What it does |
|---|---|
| `local` | plain files (the default) |
| `mirror` | files (or a database) take every write; a background sender copies to each replica |
| `remote` | a database is the primary; writes wait in `outbox/` on disk while it is down |
| `remote_cache` | a database primary plus a local copy of a session while it is used; the copy goes after `cache_idle_seconds` (default 1800) |

The rule is chosen at three levels: the session's own, then its project's, then the default.
Users, organisations and activity lines are also copied to every database store of the default rule.
Details are in `backends/` under [Files](#files).

## Interface

| File | What it gives |
|---|---|
| `mod.rs` | `new_session_id_in(MadeIn)` (the only place session ids are made: `<where>_<yyyymmdd>_<hhmmss>_<4 random lowercase letters or digits>`; CEP `sessions.create` and the terminal agent use it), `memory_root()` (`<CLUAIZ_HOME>/memory`), `session_stem(id)` (safe folder name), `all_sessions(project)`, re-exports |
| `store.rs` | trait `EventStore` (`append`, `sync`, `read`, `read_shared`, `read_page`, `header`, `set_header`, `list_sessions`, blobs, `delete_session`), `JsonlStore`, `ReadLog`, `Page`, `SessionHeader`, `HeaderChange`, `SessionFilter`, `DeleteReport`, `SEGMENT_BYTES` (8 MiB), `BLOB_BYTES` (8 KiB) |
| `store_files.rs` | Records of `JsonlStore` as files: one folder for each kind, one file for each record |
| `store_headers.rs` | Lists native session headers through the supported agents/runs hierarchy, using the configured store root, including named file stores |
| `events.rs` | `Event` (`v`, `id`, `session`, `seq`, `ts`, `kind`, `author`), `NewEvent`, `EVENT_VERSION` (1); kinds `message`, `message.edited`, `message.retracted`, `tool_call`, `tool_result`, `approval`, `context_edit` |
| `agents.rs` | agents of a session: `AGENT.md` front matter (name, description, role, model, tools, skills, agents) and the agent's session `<session>/agents/<name>` (kind `agent`, `parent`); CEP `agents.*` in `api/src/cep/methods/agents.rs` |
| `directory_picture.rs` | the name, picture and banner a user gives themselves. A picture is an image file of its own (in a database a data URL: records `user_picture` and `user_banner`): `user.json` is read at every access check and stays small, and a blob belongs to a chat with that chat's rights. `User::picture` is its version (a hash) and says whether there is one. `may_see_picture`: the user, and the people of an organisation the user owns or is in `joined` for. Tests: `test_directory_picture.rs` |
| `lock.rs` | the PIN or pattern of a user and what it stands before ([above](#the-lock-of-a-user)). Tests: `test_lock.rs` |
| `directory_org.rs` | `listed` (is somebody named in a `members` list, alone or through a team), `change_org` (read, change and save an organisation under one lock), and its logo and banner (`OrgPicture`, records `org_logo` and `org_banner`). A team opens something only to people who are still in the organisation. Tests: `test_directory_org.rs` |
| `directory_home.rs` | the folder of an organisation in `organisations/` and its parts; `make_home` makes what is missing |
| `directory_team.rs` | a team and its file `team.json` (record `team`). `fill` puts the teams into an organisation that is read, `save` writes those that changed before `org.json` gets its new number, so a stop in between is seen |
| `directory_assistant.rs` | the settings of a user's Assistant, one JSON object of at most 64 KB that the Engine does not look into (record `user_assistant`) |
| `directory.rs` | users (`users/<id>/user.json`), organisations (`orgs/<id>/org.json`), a personal organisation `org_<user>` per user; `role` is the one access rule for sessions, projects, runs, sources, artifacts and connections; `may_open` / `may_write` / `may_manage` ask it with a header (`owner`, `org_id`, `share`, `members`) and the role in the organisation (`owner`, `admin`, `member`, `viewer`: a viewer reads what is shared and writes nothing); a header without owner belongs to the local user `u_owner`. `update_user` changes one user under a lock, and a new user is made under the same lock, so first requests that come together lose nothing. `User::joined` names the organisations of others the user came into by their own act (`invites.accept`, `users.switch`) or by the Engine's owner; anybody can add anybody to an organisation of their own, so being a member alone says nothing about the user's wish. `remove_org` takes the id out again, as a later organisation may get it. Tests: `test_directory_joined.rs` |
| `backup.rs` | `create` (one zip of `memory/`, `config/`, `workspace/`, `organisations/` and `CLUAIZ.md` with a `backup.json` manifest; saved KV only when asked; folders that build tools make again and links stay out) and `restore` (what the home held moves to `<part>.before-restore-<time>` first); CEP `system.backup`, CLI `cluaiz restore`. Test: `a_backup_restores_every_file_and_moves_the_old_home_aside` |
| `activity.rs` | `usage(from, to, org, user)`: model calls per user and model for `usage.get`; one line per action (model call with tokens and time, tool step, file touched, git commit / push, agent run, session deleted; numbers and a pointer, no text); `month.json`, `overview.json`, rebuildable from the day files; CEP `activity.*` |
| `app_messages.rs` | The App's message view, initialized from the native transcript for sessions without App events |
| `file_index.rs` | The files the user sent, per chat, for one list over all chats (`sessions.files`): made from `app_messages::view`, so an edited or deleted message has no old files in it. Name, type, size, blob reference or address, never content. A file inside its message has the hash of its content as reference; `content` takes the bytes out of the message for `sessions.get_blob`. A list is used only when it is the one of the chat's last event (`is_current`); missing, damaged or older ones are made again within the time a call has, the longest unchecked first |
| `app_index.rs` | `AppIndex`: per session the App message ids in view order, a hash of each newest version and the last seq covered; `sessions.put_messages` diffs against it and reads only events after that seq (`catch_up`); a native session, a lower last seq or a missing file reads the log whole once. Run 102 (debug build, 9,000 messages of 3.7 KB): first call after a restart 222 ms with the index, 2,433 ms without (`test/cloud/runs/2026-12-04-run102-run101-fixes/results/item4_put_messages.out`) |
| `transcript.rs` | `ClientMessage`, `Logged`, `message_key`, `transcript`, `diff`, `Change`, `changes`, `change_events` |
| `unreadable.rs` | `Unreadable`, `parse`, `file`, `name`, `forget`, `is`, `list`: records that cannot be read, by kind and id |
| `external.rs` | `MemStore`, `register_external`, `forget_external`, `is_external`, `mem_store`, `store_for(session)` |
| `notes.rs` | `Note`, `Extra`, `NoteStore`, `KINDS` (`preference`, `fact`, `person`, `instruction`, `other`), `FACT_PREFIX`, `normalize_id`, `word_overlap`, `same_subject`, `similar`, `SIMILAR_WORDS` (1/3) |
| `embeddings.rs` | event kind `embedding` (`KIND`), `Source` (`chat`, `summary`, `tool`, `note`, `fact`, `agent`, `document`), `Encoding` (`f16b64`, `f32b64`), `model_key`, `text_hash`, `cosine`, `encode`, `decode`, `normalise`, `chunks`, `sections`, `embeddable`, `dead_targets`, `pending`, `coverage`, `active_model`, `chunk_text`, `Job`, `Index`, `Filter`, `Hit`, `VectorQuery`, `search`, memory sessions (`MEMORY_KIND`, `NOTES_SESSION`, `project_session`, `live_items`, `sync_items`, `item_scores`, `project_files`), `sync_document`, `resolve_texts`; settings are `cluaiz_core::EmbeddingSettings` |
| `records.rs` | `REDACTED`, `call_json`, `files_touched`, `redact`, `redact_call` |
| `prompt_overrides.rs` | Registers the core prompt callback over existing record storage, one set per Engine; `test_prompt_overrides.rs` exercises two homes and native/replica behavior |
| `backends/` | `Backend`, `Generic`, `BlobStore`, `WithAssets`, `copy_session`, `block`; `sql::SqlBackend`, `document::DocumentBackend`, `plugin::PluginBackend`, `objects::ObjectBlobs`, `mirror::Mirror`, `outbox::Outbox` (`outbox_sessions.rs` finds the nested sessions it queues), `config::{StorageConfig, StoreSpec, Rule, chain_for, set_route, route_of, sync_status, sync_now}` |

Public Rust API of `cluaiz-agents`, used by the API and the CLI. Runs on Windows, Linux and macOS.
Dependencies: `serde_json`, `zstd`, `sha2`, `chrono`, `cluaiz_core` (home folder).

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
  - **List filters:** `SessionFilter` has `project_id`, `parent` (the header's `parent` equals it)
    and `kinds` (a header without a kind counts as `chat`; empty: every kind). `SessionFilter::matches`
    is the one test: the files store applies it while it walks `sessions/`, including nested
    `agents/` and `runs/` folders, so an automation's runs (`auto_<key>_<name>/runs/<run_id>`) and
    chats nested under it are found by `parent`; the RAM store and every `Backend` (SQL, document,
    plugin) apply it to `headers()`; cache, outbox, mirror, lazy and assets stores pass the filter to
    their inner store. Why one function, not a filter per backend: a new filter field then works in
    every store at once. Not taken: a filter in `sessions.list` only, because `all_sessions_matching`
    callers and plugin stores would each need their own copy. Tested in the shared conformance
    test (every backend) and `store::headers` (nested folders); 2026-12-21: `cargo test -p
    cluaiz-agents`, 329 passed, 0 failed, 3 ignored (Postgres, MySQL and MongoDB conformance run only
    with their `CLUAIZ_TEST_*_URL` set).
- `backends/`:
  - **Logic:** a store is chosen per session by `config/storage.json` (`backends/config.rs`): named
    stores, and a rule (primary, replicas, assets store, `never_remote`, `local_cache`) at three levels, the session's
    own, then its project's (from `memory/routes.json`, session id → project id), then the default.
    No file: everything stays in the files store, as before. Each database adapter is one
    `Backend`: SQL (`sqlx` with its generic driver: one code path for SQLite, Postgres, MySQL;
    tables `cluaiz_events` with key `(session_id, seq)` and unique `(session_id, id)`, `cluaiz_sessions`
    with `org_id` and `owner` columns (an automation and its runs are filed under the organisation of their project's
    record in the same database; writing a header asks no other store, see `directory::named_org`), `cluaiz_blobs`; on Postgres both session tables have row level
    security: a database role other than the Engine's sees only the rows of the organisation named
    by `SET cluaiz.org_id`), document databases (MongoDB: one document per event, blobs in 8 MiB parts,
    because a document is capped at 16 MiB), store plugins (JSON-RPC 2.0 over HTTP, methods
    `store.*` listed in `plugin.rs`), object stores for blobs (`object_store`: local, S3-compatible,
    Google Cloud, Azure).
  - **Flow:** a remote primary sits behind an `Outbox`: an append is written to
    `memory/outbox/<store>/<session>/pending.jsonl` and sent by a background thread; while the store is
    down, reads answer "unavailable" at once for `down_for_seconds` (default 15) instead of waiting, and
    appends keep working. A call to a SQL or document database waits at most `connect_timeout_seconds`
    (default 3) for a connection. Both are per store in `config/storage.json` (and `storage.set_store`);
    0 is refused. Run 101 measured 10.0 s for the first write with the database down (the old fixed
    timeout); run 102 measured 3.01 s with the default and 1.01 s with `connect_timeout_seconds: 1`
    (`test/cloud/runs/2026-12-04-run102-run101-fixes/results/item6_timeouts.out`).
    Replicas sit behind a `Mirror`: the primary takes every write; a background sender copies new
    events, their blobs and the header to each replica, using the replica's own last seq as its
    cursor, and compares every session every 5 minutes. `WithAssets` moves large fields to a separate
    blob store before the events reach the primary. Storage modes, all from the same rule: `local`
    (files primary), `mirror` (replicas), `remote` (a remote primary) and `remote_cache` (a remote
    primary with `local_cache: true`): `backends/cache.rs` keeps a files copy of a session while it is
    used, writes go to the remote store first and then to the copy with the same ids and seqs, and a
    session idle for `cache_idle_seconds` (default 1800) loses its copy once the remote store has
    every event; opening it again fills the copy from the remote store. Users, organisations and
    activity use direct record writes (`backends/records.rs`) through the configured primary and
    replicas. Remote record writes share the session outbox worker, without a separate sender
    or per-store file-change cursor.
  - **Why:** any database without new Engine code per database (one adapter per protocol, a
    plugin for anything else), and one session in several stores at once.
- `app_messages.rs`:
  - **Logic:** the App's message objects as `app.message` events (a newer version has the same
    `msg_id`), deletions as `app.message.deleted`; `fold` gives each message's newest version in
    the order the messages first appeared. `native_messages` builds the first view from the
    transcript; a logged `attachments` list becomes the App's `{id, name, type, size}` (an http(s)
    source also as `previewUrl`, without a query string or fragment), and a message with files but no text is shown
    (`native_messages_show_their_attachments`).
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
- `records.rs`:
  - **Logic:** What a tool call touched (`files_touched`) and the call with secrets replaced by
    `[redacted]` before it is logged.

- `embeddings.rs`:
  - **Logic:** A vector is an event of kind `embedding` in the session's own log, appended after the
    event it embeds through the same `EventStore`, so every store (file, SQL, Mongo, objects, plugin)
    keeps vectors with no code of its own. Fields: `target`, `chunk`, `chunks`, `source`, `model`
    (`model_key`: id and file size), `dims`, `hash`, `enc`, `vec`; author `{"agent": "embedder", "model": <key>}`.
    Embeddable: `message` / `message.edited` (user, assistant), the App's `app.message` (not system
    or tool), compaction summaries (`context_edit` op `compaction`, `detail.summary`), `tool_result`,
    and items `note` / `fact` / `document` (`ref`, `text`). `pending` lists the live texts without a
    vector of the model their source uses (a changed text is embedded again); `Index::build` keeps
    the newest vector per (target, chunk) of one model key and leaves out dead targets (a later
    `supersedes` or `retracts`, an `app.message` replaced by a newer version of its `msg_id` or
    deleted); `search` ranks by dot product of normalised vectors, only within one model key,
    filtered by source and time. `active_model` keeps an old key serving a session until the new
    one covers `switch_at_coverage` of its chunks.
  - **Memory sessions:** notes in `memory_notes`, each project's facts and files in
    `memory_project_<hash of the root>`, header kind `memory` (left out of `sessions.list`).
    `sync_items` adds, replaces (`.edited`, superseding) and, for a complete list of a ref prefix,
    retracts items; a note matched in chat costs one query embedding plus its own if missing.
  - **Long texts:** fields over 8 KiB are blobs; `resolve_texts` reads them back before
    chunking. `embedding` events themselves are never moved to blobs (`backends::move_large_fields`):
    every search reads them.
  - **Settings:** `config.set` section `embeddings` (`engine/core/src/embeddings.rs`,
    `docs/engine/embeddings.md`). The queue and search are in `api/src/handlers/embedding_index.rs`.

## Failure and recovery
- **Crash mid-write:** the cut line is skipped and reported on the next read
  (`ReadLog`); later events are kept.
- **Disk full / write error:** the append fails and the error goes up to the caller; the session
  answer is not lost, only its log line.
- **A record that cannot be read** (cut off, empty, or of a form this version does not know): the lists leave it
  out and go on, reading it alone is an error, nothing is written over it, and nobody opens a chat through it.
  `unreadable.rs` names its kind and id, once in the log and in `unreadable::list()`, which `system.info` gives the
  machine's own user; its content is named nowhere. A chat with a line that cannot be read and a day of activity
  lines are named too.
  Lines of `notes.jsonl` that cannot be read stay in the file. Checked in files, SQLite, Postgres and MongoDB with
  a cut off and an empty record of each kind (`test_saved_data.rs`).
- **A stop in the middle of a write:** a session header, user, organisation and project file is written beside the old
  one and is on disk before it takes its place (`write_whole`). A test kills a writing Engine six times in each of
  the four stores: every record is whole. A power cut was not tested.
- **Embedding model removed or changed:** its vector file is dropped; notes fall back to word
  matching (`api/src/handlers/chat/semantic.rs`).
- **Temporary sessions (`temporary_chat`):** nothing is logged.
- **Remote primary down:** new events wait in the outbox (on disk) and are sent when it is back;
  a session never written on this machine while the store is down cannot be numbered, and that
  append fails with a clear error. Reads fail fast with "not reachable now".
  `sessions.put_messages` then diffs against the session's last App message index (`app_index.rs`), so
  only new, changed and removed messages are queued. Run 101 queued the whole list again (12 events in
  the database instead of 7); run 102 (a store plugin switched off and on, `scripts/plugin_store.py`):
  2 events queued, 7 in the store after it came back (`results/item5_store_down.out`, 4 checks, 0 failed).
  Without an index (first save of the session on this machine) the messages are still queued as sent.
- **Remote database down when the Engine starts:** a remote store is connected on first use and again
  after a failure at most once per `down_for_seconds` (`backends/lazy.rs`), behind the outbox from the
  start. Before, it could not be opened, so every call waited `connect_timeout_seconds` and writes were
  refused. Run 102: after a restart with the store down, writes to a known session were queued in 0.04 s
  and reached the store once it was up (`results/pending_store_down_at_start.out`, 3 checks); with an
  unreachable SQL host the calls after the first failed in 0.03 to 0.06 s instead of 3 s each
  (`results/pending_sql_never_reached.out`). A new session still cannot be made while its store has
  never been reached (the outbox cannot number it).
- **Session deleted while the outbox sends it:** each delete is counted per session; a send that
  read the queue before the delete removes what it sent and leaves the new queue for the next pass,
  and its failure does not mark the store down. Before this, a stale send could fail and make reads
  answer "not reachable now" for a while (`test_outbox_store_conformance` failed in about 2 of 5
  full runs; after the fix 5 of 5 passed).
- **Remote primary down, header reads:** the outbox keeps each session's last seen header in
  `memory/outbox/<store>/<session>/header.json`; while the store is down, the access check and the owner
  claim read that copy, so `sessions.put_messages` on a session used on this machine is queued instead
  of failing (run 101: before the fix, Postgres or MongoDB stopped made every `sessions.put_messages`
  fail with `pool timed out` / `Server selection timeout` at the header read;
  `test_a_session_used_here_keeps_its_header_while_the_remote_is_down`).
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
| An organisation marked by `orgs.delete` is removed by a server job (at start, then hourly) once its own `deleting_after` has passed: its projects go back to their owners first (`org_end.rs`), then its other sessions (the `sessions.delete` path), then its folder; users stay (`directory::orgs_due`, `remove_org`, run 98) | the date comes from the org's `delete_after_days` setting (default 30), never a constant; a failed session keeps the org for the next check | removing at the `orgs.delete` call (no time to undo) |
| Users, organisations and sessions are separate lists; a session names its org and owner in its header | the owner's rule (2026-12-03): deleting an organisation must not delete everything in one step, and one user's sessions never reach another; sessions nested inside an org folder (one delete removes all) |
| Vectors are `embedding` events in the session log, f16 little-endian in base64, scaled to length 1 | one storage path for chat and vectors on every backend; f16 is 2,048 characters for 768 dims (f32: 4,096; a JSON number list about 7,500) and its worst cosine error on 1,000 random 768-dim pairs was 0.000032 | a vector table per database; JSON float arrays; int8 (needs a scale per vector) |
| Append-only JSON-lines files | they survive crashes and any tool can read them; a line cut by a crash is skipped and reported (test below) | a database |
| Edits and deletions are new events, nothing is removed | clients resend the whole conversation; history keeps what changed | rewrite the log |
| Notes proposed by the model wait for the user | nothing is stored about the user by guessing (`test_proposals_wait_for_the_user`) | store at once |
| A session list reads headers, pages read from the end | opening or listing sessions must not cost the whole log (`test_full_segments_are_compressed_and_still_read` pages across segments) | read the whole log and cut it |
| A client may give an event its own id (`NewEvent::with_id`); a repeat of that id is skipped | a retry after a network drop must not store a message twice (`test_a_retry_after_a_restart_is_stored_once`); the store remembers the ids of the open segment plus 10,000 more per session, so the check does not grow with the session | look up every id in the whole log |
| `put_events` copies events with their id and seq; seqs at or below the last are skipped, a gap is refused | replicas and imports can send the same copy twice without harm, and a lost event is noticed instead of renumbered | renumber copied events |
| The first append after a restart reads only the end of the log | the next seq and recent ids come from the open segment (or the newest closed one), so append time does not grow with the session | read the whole log once |
| Two Engines on one database: an append refused by the (session, seq) key is numbered again after the other writer's, up to `SEQ_RETRIES` (8) times (`Generic::append`) | the per-session lock is per process; a lease table would add a write per append (test `test_two_writers_on_one_database_keep_every_event_once`: 2 writers x 40 events, SQLite and Postgres 16, seqs 1..80) | a lease row per session |
| Two Engines write one record at the same moment: a write refused by the taken key is done again, up to the same number of times (`Generic::put_record`) | the refusal counted as a store that is away, and for `down_for_seconds` every read failed; an upsert of its own per SQL dialect (test `two_writers_of_one_record_do_not_refuse_each_other`) |
| Database adapters implement a small `Backend`; `Generic` adds seq numbers, client ids and blobs once | a new database is one small adapter, and every adapter passes the same `conformance` test | a full `EventStore` per database |
| One SQL adapter over `sqlx`'s generic driver | SQLite, Postgres and MySQL with the same queries; only placeholders and three column types differ | one adapter per SQL database |
| sqlx 0.9 without its `mysql-rsa` feature (2026-12-07) | sqlx 0.8 pulled `rsa` 0.9, open advisory GHSA-c38w-74pg-36hr (Marvin timing attack, Dependabot alert #80); without `mysql-rsa` no `rsa` crate is built. MySQL then needs TLS (or `mysql_native_password`) for `caching_sha2_password` sign-in, which sends the password inside TLS instead of RSA-encrypting it. Dynamic SQL is marked `AssertSqlSafe`: it is constant text plus placeholders, values always bound. Tests: `memory::backends::sql::tests` 5 passed | stay on sqlx 0.8 with the advisory open |
| A remote primary always gets an outbox | a network drop must not block or lose a message (`test_messages_wait_in_the_outbox_while_the_remote_is_down`; live with Postgres stopped, below) | write straight to the network |
| A replica's own last seq is its cursor | nothing else to save or repair; a replica that was down catches up (`test_one_session_in_three_replicas_and_a_late_one_catches_up`) | a cursor file per replica |
| The App's messages are events in the session's log | one place for the session; the old App file copy rewrote the whole session on every message | a second store for the App |
| Pages read the open segment backwards in 256 KiB chunks | opening the last page costs the same at 1,000 and 1,000,000 events (`test_a_million_events_open_and_append_stay_flat`: 21 ms and 39 ms) | parse the whole open segment (1 s at 8 MiB in a debug build) |
| One folder per session: log, header, ledger, `blobs/`, `kv/` (saved KV), `checkpoints/` (agent) | the owner's rule (2026-12-03): nothing of a session scattered across `memory/blobs`, `kv_cache/sessions` and `sessions/`; deleting a session deletes its folder (run 91: `sessions.delete` removed log, ledger and 70 MB of KV) | shared content-addressed blobs (the same file in two sessions is stored twice now) |
| The list of sent files asks the store for the last seq, not only the header (`file_index::is_current`) | the header follows the events in `sync`; an Engine stopped between the two leaves it behind, and a deleted message would keep its file in the list (test `an_event_without_its_header_is_seen`). The header is asked too, because plain files do not show what another Engine appended | `header.last_seq` alone: no question to the store, but wrong after such a stop |
| A file inside a message (a data URL) stays there; its reference is the hash of its bytes, and `file_index::content` reads it out when it is first asked for, all files of the chat at once, into the chat's `blobs/` | no message is rewritten, so every App reads its messages back as before; a chat that nobody opens this way costs no disk; deleting the chat deletes the folder. Chats from before need nothing but a new list (`FORMAT`) | a blob when the message is stored: each file twice on disk from then on, and old chats need a pass over every log. A reference in the stored message: an older App or another Engine on the same database reads a message without its file |
| Header refreshed in `sync`, not in `append` | one small write per turn instead of one per event | rewrite it on every append |
| Secrets are redacted before an event is written | the log must not keep keys (`test_secrets_are_redacted`) | redact on read |

## Tested

Files the user sent (2026-12-25, Ubuntu 24.04 VM, 16 vCPU, network disk): `cargo test -p cluaiz-agents --lib file_index`
4 passed (each on plain files and on a shared SQLite store), `cargo test -p cluaiz-api --no-default-features --test cep_files_contract`
4 passed. 100 messages with a picture of 1 MB each, release build (`-- --ignored --nocapture speed_of_pictures`): first
list 568 ms, later ones 1.1 ms; content of the first picture 431 ms, of the other 99 a median of 1.8 ms.
Speed of the list alone, release build, chats of 20 messages with 5 files
(`CLUAIZ_ITEMS=2000 cargo test --release … --test cep_files_contract -- --ignored --nocapture`):

| Call | 1,000 chats | 2,000 chats |
|---|---|---|
| First ever, no lists on disk | 200 ms | 401 ms |
| First after a restart, lists on disk | 122 ms | 247 ms |
| After that, median of 20 | 15.7 ms | 31.4 ms |
| Part of it: `last_seq` of every chat, first time / later | 82 ms / 0.1 ms | 170 ms / 0.2 ms |

Each first call was complete in one go. The logs were in the memory of the OS, so a disk read for the first
time takes longer; a call then ends after about 500 ms (`FILES_BUDGET`) with `building: true`.

Run 101 (2026-12-04, Google Cloud `e2-standard-4` CPU VM, Ubuntu 24.04, Qwen3 4B Q4_K_M, isolated homes,
port 8011; write-up with every number in
[test/benchmarks/memory-and-storage.md](../../../test/benchmarks/memory-and-storage.md#run-101), logs in
`test/cloud/runs/2026-12-04-run101-memory-e2e-vm/`):
- `cargo test -p cluaiz-agents --lib memory::` against Postgres 16, MariaDB 10.11, MongoDB 8.0 and an
  S3-compatible server (moto): 44 passed; 46 after the fix below.
- One chat with agents poet and researcher, and checker under researcher (`agent_run` tool, `agents.run`):
  24 checks, 0 failed. The folder tree is as shown above, every event names its author, and the chat
  has `tool_call` / `tool_result` / `agent.asked` / `agent.answered`, activity lines and `kv/` in each folder.
- 9,000 messages in a chat and in its agent session: 3 closed segments each (about 75 KB per 8 MiB),
  `sessions.page` returned every event once, and the last page opened in 7 to 36 ms. A retry with the
  same `write_id` was stored once, before and after a restart.
- `ledger.json` (release build): 7.5 MB and 41 ms per turn at 10,000 tool turns; 75.4 MB and 474 ms at
  100,000 (`lifecycle::ledger::tests::test_ledger_turn_cost_as_it_grows`, ignored). Since run 102 the
  ledger is `ledger.jsonl`, append-only with snapshots: 1.2 ms per turn at 10,000 and 8.0 ms at 100,000
  (65.9 MB; first read after a restart 510 ms), same test, release build, Windows 11
  (`test/cloud/runs/2026-12-04-run102-run101-fixes/results/item2_ledger_scale_release.out`). Old
  `ledger.json` files are moved once by `scripts/migrate_ledger_jsonl.py` in that run folder.
- Storage modes: mirror 6 / 6 and remote_cache 9 / 9 checks passed. remote and the MongoDB primary
  passed after the outbox header fix (commit 6aee5cf2, see Failure and recovery). Records reached the
  database in all four modes.
- Failure: a cut line after a crash was skipped and reported, and the next seq followed. A full disk
  gave the caller `os error 28` and the earlier events stayed readable. `kv.max_disk_gb` 0.0001 removed
  every saved KV and no log. `sessions.delete` removed the chat folder with its agents and KV.
- `orgs.delete` with `delete_after_days: 0`: the removal job removed the organisation and its sessions
  and kept the users. Through the API every key was the owner (`u_owner`) then; since run 102 each key
  is its own user (below).

Run 102 (2026-12-04, Windows 11, isolated homes, port 8011,
`test/cloud/runs/2026-12-04-run102-run101-fixes/`): two named keys were `u_token_alice` and `u_token_bob`;
bob gets `session_not_found` for alice's `share: owner` session (read, write, chat request, not listed) and
reads her `share: org` session after `orgs.add_member`; the session token and requests without a key
(auth off) are `u_owner` (28 checks, 0 failed).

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
(`CLUAIZ_TEST_S3_URL`, `_ENDPOINT`, `_KEY`, `_SECRET`) passed on a Linux VM in run 101 (below).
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
`test_secrets_are_redacted`, `test_reserved_fields_cannot_overwrite_the_event`.
Embeddings (`embeddings.rs`, 9 tests, 2026-12-05): edits, retractions, compaction summary, a model change and memory items on `JsonlStore` (also after a reopen), `Generic` (`RamBackend`), the plugin store, and live Postgres 16, MariaDB 10.11 and MongoDB 7 (`CLUAIZ_TEST_EMBED_POSTGRES_URL`, `CLUAIZ_TEST_EMBED_MYSQL_URL`, `CLUAIZ_TEST_MONGODB_URL`); App messages; long messages from blobs; project files; 5,000 messages indexed and searched in 147 ms (26 dims). Through the Engine (run 103, `test/cloud/runs/2026-12-05-run103-embeddings/`): 20 checks, 0 failed, search over 3,000 vectors p50 75 ms; the move of `vectors/*.json`: 5 checks. Rerun: `bash test/cloud/runs/2026-12-05-run103-embeddings/scripts/run_store_tests.sh <out>`.
Part of `cargo test -p cluaiz-agents`: 161 passed, 1 ignored on 2026-11-21 (Windows 11).

Long-session memory through the Engine: `test/context-runtime/memory_suite.py` and `memory_journeys.py`
(results from October 2026, not rerun since).

Automation definitions use `automation` records and saved per-automation state
uses `automation_run`, with keys `<project>/<file>` and
`<project>/<automation>/<state file>`. The Automation RunStore host
forwards them through this record layer; native owners retain project/state files.
Run headers and events remain sessions in the existing EventStore. Native header
discovery includes nested agents and runs in the configured store root; the
focused native-root test passed 1/1 (run 125). See
[Automation](../../../automation/README.md) and run 125 in the benchmark record.

Outbox session deletion reports the actual queue files and bytes removed locally
as well as the remote deletion count. A queued-only session can still have no
remote events, so a remote-only count underreported acknowledged local deletion.
The sender remains asynchronous; deletion does not force a flush. Local filesystem
errors except NotFound and remote deletion errors are returned. The queued-only
regression pauses the sender and keeps the existing conformance assertion.

Outbox reads are optimistic. `read` takes the session's change counter under its lock, reads
the remote log without the lock, then takes the counter again under the lock. The counter moves,
under that lock, whenever the sender takes events out of `pending.jsonl` (only after the remote
store holds them) and whenever the session is deleted. Unchanged, the remote log and the queue
read under that same lock are what a fully locked read gives; queued events after the log's last
seq are added unless the log already holds their id (sent, not yet taken out). Changed, the read
is tried again, and after 2 optimistic tries the last one holds the lock across the remote read,
which is always right. The counter moves only when a send succeeds or a session is deleted, so a
store that is down does not push reads onto the lock: its read fails at once. `read_page` does
the same with the queue it was bounded by. A read blocks an append only on
its last try, for one remote read, when the queue was sent or the session deleted during both
earlier tries; other calls still hold the session's lock across a remote call: `known()`
(the first use of a session here reads the remote last seq), `delete_session`, and the sender's
delete of a session that was deleted while it was being sent. Just before its remote append (after
the blobs are uploaded) the sender checks the delete counter again under the lock, so a session
deleted while queued is not appended; a delete that lands during the append itself is caught after
it, under the lock, and the sent events are deleted again (they can be seen for that moment).
`Generic::sync` writes the header under the session's lock: the sender's sync read the header
before a `set_header` and wrote it after, losing the new title or project. `Outbox::set_header`
reads the header again before it writes the queued last seq and applies its own change to it
again; a change another call makes between that read and the write is still lost (Pending).
Tests (`backends/test_outbox_reads.rs`, a fake remote whose reads pause on a channel): an event
queued and sent during a read is not lost (the joined-queue read of 7268e959 returned seqs
1..11 and 13), a session deleted and restarted during a read is not mixed (that read returned the
old events), an append during a paused remote read returns at once, and a read or page that keeps
changing falls back to the locked read and is complete. Stress: the outbox conformance test under
load (three copies of the full agents suite running alongside), 200 runs each: before any fix 10
failed (missing event at `store.rs:797-800`, lost project at `store.rs:835`); with the optimistic
reads 0. Rerun: `cargo test -p cluaiz-agents --lib --no-run`, then loop the test binary with
`memory::backends::outbox::tests::test_outbox_store_conformance` while the whole binary runs in
parallel.
Run125: focused regression1/1 passed; full release memory86 passed,0 failed,
1 existing ignored stress test (4.85s). Rerun with an isolated home:
`cargo test --release -p cluaiz-agents --lib memory:: -- --nocapture`.

Prompt overrides use `prompt` records, keyed by the prompt id: one set per Engine, in files and in
a database. They are shared Engine instructions, not caller-private data. The record is in the
machine's own user's Personal, so neither opening nor deleting another organisation changes a prompt. Each
body contains optional current text and its newest20 history entries. Reset
clears the current text and retains history. The `prompt_overrides.rs` adapter
registers the core hook during tools/workspace startup and rejects a Store for
a different Engine home. Database reads use the primary; missing override means
the embedded default, never stale native text. Malformed records and unavailable
primaries return errors. Native owners use `put_native`, so files-primary writes
retain native files and replica writes without duplicate file records.

Run126: `cargo test --release -p cluaiz-agents --lib memory:: -- --nocapture`
passed87, failed0, with1 existing ignored scale test (4.91s). The prompt fixture
uses two homes sharing SQLite and checks create/edit/reset/history, organisation
namespaces, primary errors, native copies, real replica text and no duplicate
files-primary records. A focused run also passed1/1 (3.23s). See the prompt case
in [the storage benchmark](../../../test/benchmarks/memory-and-storage.md).

Organisation instructions use `org_rules` records keyed and tagged by org id.
`directory::org_rules` reads the database primary when selected; a missing row
is empty and a failed read returns an error rather than stale native text.
`set_org_rules` retains `orgs/<id>/AGENTS.md`, shares a lock with org removal,
checks the organisation exists and enforces the same 256 KiB limit as CEP.
Removal also deletes the rule record. Agent prompt assembly reads this same
owner before the session rules. Native and database writes are separate steps;
a later failure is returned and does not roll earlier writes back. Existing
member/admin checks stay in the API. The backend/outbox implementation is reused.

Run127 organisation-rule checks: the focused two-home SQLite test passed1/1
(0.78s); full release memory passed88, failed0, with1 existing ignored scale
test (5.30s). Create/edit/clear/delete, replica text, missing/invalid targets,
oversized writes and unavailable primary are covered. Rerun the full memory
command above; see the organisation-rule case in the storage benchmark.

`backends::records::copy_kind` copies one kind of record envelope between named
backends and verifies the read-back. It preserves body strings and extra envelope
fields; repeated copies replace the same ids. For an idle target, the highest
note number stays at the greater source/target value. Source and target writers
must be stopped for the whole operation, including other Engines or direct
backend clients. The caller must arrange this: read-back checks are not a
distributed transaction or an atomic counter update. A failed copy can leave
earlier target writes. The `KINDS` list names the Engine-owned record kinds.
This primitive does not export/import native owners or wire CEP by itself.

`NoteStore::native_snapshot` and `merge_native` are explicit native-file copy
boundaries. They ignore storage routing and do not write replicas. A snapshot
reads every note line strictly, folds repeated ids, and keeps deleted ids reserved
through notes.seq. Merge replaces matching ids and retains target-only notes;
the greatest source/target/note number is kept. Invalid ids, JSON, unreadable
files or corrupt sequence values fail instead of silently dropping data. The
whole operation holds the note lock; other processes must still be stopped.
Native writes reserve the sequence before replacing notes, so a failed replacement
does not make a copied id reusable. These two file changes have no rollback.

`directory::native_records` and `merge_native` copy native user, organisation
and organisation-rule files independently of configured stores. Matching ids
and organisation tags are checked before import. JSON fields beyond the typed
metadata are retained. Copy metadata before rules; absent rules export an empty
value so an existing destination rule can be cleared. Invalid metadata and I/O
errors stop the operation. These helpers neither read stale generic file records
nor change routing or replicas. Callers must stop other writers throughout copy.

Run127 native directory checks passed2/2 (1.25s); the full release memory suite
passed95, failed0, with1 existing ignored scale test (21.78s). Rerun with
`cargo test --release -p cluaiz-agents --lib memory::`. The storage benchmark
records the exact-byte round trip and rejected corrupt/foreign/orphan inputs.

`activity::native_snapshot` and `merge_native` read and merge native activity
independently of primary routing. Source ids must be unique, and timestamps must
match the day/month files. Merge replaces matching ids, retains target-only
records, and rebuilds day files plus month/all-time totals, including emptied
days after a timestamp changes. These helpers do not write database records or
replicas. Other writers must be stopped; file errors can leave a partial copy.
Day order and first/last use parsed instants, preserving the original timestamp
text. Token/time/line totals that overflow fail before files are changed.

Run127 native activity checks passed3/3 (0.31s). The full release memory recheck
passed98, failed0, with1 existing ignored scale test (20.21s). Its first run
failed the unchanged SQL two-writer case; the benchmark keeps both outcomes.

`agents::native_records` combines native session headers with traversal of agent
and run folders. Headers identify hashed paths; traversal also finds nested
definitions with no child header. An AGENT.md with no recoverable logical id
fails the inventory instead of being silently omitted. `merge_native` checks
the native session organisation and preserves exact front matter/text. Copy
headers first. Helpers ignore routing/replicas; all other writers must be stopped.

Run127 native agent checks passed2/2 (0.28s); full release memory passed100,
failed0, with1 existing ignored scale test (5.54s). The benchmark includes the
headerless-run regression, hashed-header recovery and unrecoverable-id rejection.

## Pending


| Item | Why it matters | Needs |
|---|---|---|
| Files sent through the chat API without an App record have no `ref` in `sessions.files` | their blob is the data URL as text, not the bytes, so an app cannot open it like the others | keep such attachments as bytes |
| `sessions.files` with chats on a database over a network | it asks the store once per chat; measured on plain files only (above) | a store call that gives the last seq of many chats |
| PostgreSQL/MySQL append locks need runtime acceptance | Run128 proves SQLite contention and rollback; server lock paths have source review only | Run the same conformance and concurrency checks against configured servers |
| Concurrent storage copy | A live writer can change records during a copy | Stop other writers first. Consider enforcing an exclusive maintenance window. |
| Database activity reads load every line. Usage filters a whole date range in one pass. | activity growth increases read work | move the date filter into the store query when activity grows |
| Old vector lines of a removed or replaced model stay in the logs | they are never read (another model key) but take disk until the session is deleted | a compaction of embedding lines per model |
| Rerun the memory journeys on the current Engine | their results predate later memory changes | a recorded run |
| A long chat with many nested agents through the Engine | the million-event test is on the store alone; no end-to-end run with years of turns and many agents | a recorded long run |
| Queued events numbered behind the remote store (another Engine wrote the session meanwhile) | `read` adds only queued events after the remote log's last seq, so such an event is not shown until it is sent | number queued events from the remote store's last seq when it is known, or show them by id |
| A session deleted and started again while its events are being sent | the sender then deletes the session on the remote store, with the title and owner already set on the new one; if that delete fails, the old events stay on the remote store | a delete limited to the events of that send, and a retry of a failed one |
| Page order when the remote store numbered queued events lower | a page read between the remote append and the queue removal can hold those events out of order | join the page by id and the remote store's number |
| Two `set_header` calls on one session behind an outbox | `Outbox::set_header` writes the queued last seq with a header it read again just before; a change between that read and the write is lost | a header change applied by the store under its own lock (a `set_last_seq` call) instead of a whole-header write |
| `parent` and `kinds` filters on Postgres, MySQL and MongoDB | the filter runs on the headers each backend returns, so it needs no SQL; the conformance test that checks it ran on files, RAM, SQLite, plugin, mirror and outbox stores only | the conformance run with a configured server |
| Listing reads every header, then filters | `parent` and `kinds` do not make the walk cheaper; a home with very many sessions reads them all per call | an index of headers by parent and kind when listing gets slow |
