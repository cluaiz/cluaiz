# Memory and storage

## Answer

| Area | Latest result | Run |
|---|---|---|
| [Windows round trip](#run-138-2026-12-14-windows-storage-round-trip) | All 12 kinds populated in four transfers | 138 |
| SQL session append contention and whole agents gate | Exact SQLite two-writer release test passed 50 consecutive rounds; three whole-crate rounds each passed 287 library+11 integration, zero failures | 128 |
| Organisation rules in primary SQLite and agent prompt assembly | 88 memory,134 API library passed; focused two-home and prompt-order checks passed | 127 |
| Prompt override primary-read callback contract | 76 core,87 memory,133 API library passed; two homes sharing SQLite; CEP outage and docs checks passed | 126 |
| Automation definitions, saved run state and cross-home run discovery | 3 host tests; core 73 + 1 + 6 + 20 + 20; 10 final live checks; release memory86 passed,1 existing ignored; independently reviewed | 125 |
| Projects and facts: files plus primary SQLite, whole-operation locks | 25 workspace; 84 memory; 1 API guard; 2 depth tests passed; separate Engines remain last write wins | 124 |
| Agent definitions in primary SQLite; native note duplicates and replica retry | 3 focused tests passed; full memory suite 83 passed, 0 failed, 1 existing ignored | 123 |
| Notes in primary SQLite, replicas and interrupted mutations | 8 note tests passed; full memory suite 81 passed, 0 failed, 1 existing ignored | 122 |
| Users, organisations and activity read from the primary database | 79 passed, 0 failed, 1 existing ignored test; two isolated homes sharing SQLite | 121 |
| Record layer, existing outbox and local storage regressions | 77 passed, 0 failed, 1 existing ignored test; no live server database run | 120 |
| Store contract on real servers (Postgres 16, MariaDB, MongoDB 8, S3) | 44 passed, 0 failed; 46 after the fix and the new tests | 101 |
| One chat, 2 agents, 1 nested agent through the Engine | 24 checks, 0 failed | 101 |
| Long chat and agent session past 3 closed segments | 10 checks, 0 failed (after a fix in the test script) | 101 |
| `ledger.json` at 100,000 turns (release build) | 75.4 MB; one turn 474 ms; it grows with every turn | 101 |
| `ledger.jsonl` at 100,000 turns (release build, append-only) | 65.9 MB; one turn 8.0 ms; first read after a restart 510 ms | 102 |
| Users and organisations | 9 checks passed, 1 failed: API keys are not separate users | 101 |
| Storage modes: mirror, remote, remote_cache, MongoDB primary | 1 Engine bug found and fixed; after the fix every check passed except a count the test script got wrong | 101 |
| Failure and recovery (crash, full disk, KV limit, delete) | 9 checks, 0 failed | 101 |
| Embeddings as session events: store tests on Postgres 16, MariaDB 10.11, MongoDB 7 (conformance + embeddings lifecycle) | 59 passed, 0 failed | [103](../cloud/runs/2026-12-05-run103-embeddings/SUMMARY.md) |
| Embeddings through the Engine: queue, search, edits, deletes, documents, users, model change, restart, 3,000 messages, rate limit | 20 checks, 0 failed; search over 3,000 vectors p50 75 ms (debug build, CPU, query embedded) | [103](../cloud/runs/2026-12-05-run103-embeddings/SUMMARY.md) |
| Embeddings on cloud VMs: S3 (moto) store tests, Postgres and MongoDB+S3 primaries, small e2-medium with defaults, L4 GPU, kill -9 mid-queue | 60 store tests and 5 × 20 end-to-end checks, 0 failed; small machine peak RSS 110 MB; kill -9: 0 lost, 0 duplicate vectors | [104](../cloud/runs/2026-12-05-run104-embeddings-vm/SUMMARY.md) |

Below: every current run of this test type, newest first, in full.

## Run 128 (2026-12-10): SQL session append contention

The unchanged two-writer SQLite test passed 50 consecutive release runs with
zero failures. Median test time was 0.57s, range 0.52-0.84s; compilation excluded.
The first release compilation took 11m33s. Three subsequent whole-crate release
rounds passed; no failed or filtered tests in those rounds.

Windows 11, Ryzen 7 7435HS, 25,439,199,232 bytes physical RAM, RTX 3050 A 4094MiB;
rustc/cargo 1.94.1. No model or provider request. Source base 2c05c3af plus the
lock fixes and project codec. setup.json preserves the first fixture's hashes;
native-child-setup.json records the final fixture, source/binary/raw SHA-256 and
results. Test-start HEAD was not captured; recording HEAD is listed separately.
Each phase creates its own CLUAIZ_HOME; Cargo parallelism stays
at its default. No Engine server or owner data is used.

`Generic::append` prepares stable ids/timestamps once. SQL takes its write lock
before reading ids and MAX(seq), then inserts and commits within that lock.
SQLite uses BEGIN IMMEDIATE; Postgres uses a session advisory transaction lock
with READ COMMITTED; MySQL uses GET_LOCK and releases it after commit. MySQL
error cleanup closes a connection that might retain the named lock. Existing
bounded retries add random jitter as a backup, rather than allocating unlocked.

Two new SQLite debug regressions passed 2/2 in 0.57s: overlapping client retries
store 40 unique events with contiguous sequences; a failed two-event batch rolls
back completely and a second writer can append at sequence 1 afterward.

Rerun from the repository root:
`& test/cloud/runs/2026-12-10-run128-release-blockers/probe.ps1 -Phase sql50`.
Use a fresh run folder: the script refuses to overwrite recorded rounds.
`-Phase full3` runs the whole agents crate three times and requires doc tests.
The final fixture uses `-Phase full3 -Attempt native-child`.

| Round | Library passed | Integration passed | Failed | Existing ignored | Library seconds | Integration seconds |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 287 | 11 | 0 | 6 | 19.75 | 6.41 |
| 2 | 287 | 11 | 0 | 6 | 19.53 | 6.54 |
| 3 | 287 | 11 | 0 | 6 | 52.21 | 6.49 |

All rounds reach doc tests, which contain zero examples. Three existing library
tests and three external/OS integration tests stay ignored; none were added.
Earlier five-second Start-Process fixture failed (286 passed, 1 failed, 3 ignored; 21.47s); the instrumented
debug run localized it to child launch or the immediately following milestone write.
The native-child correction passed 287/0/3 debug in 19.56s, then the rounds above.
See the [sandbox benchmark](os-sandbox.md) for the fixture and path diagnostics.
CLI build `cargo build -p cmd` passed in 15.87s. Clippy remains blocked by unchanged
cep/envelope.rs67 and core/units.rs39; no warnings were suppressed.
The separate release memory filter passed 102, failed 0, with 1 existing ignored
scale test in 40.32s after recompilation (15m10s); final-checks.json records it.
The cycle checker's thirteen regressions and scoped code/writing gates passed;
its correction is workspace commit eb7a370. No test assertion was weakened.

Postgres/MySQL servers were not configured: those lock paths have source review,
not runtime acceptance. SQLite results do not establish cross-server behavior.
These checks validate the project codec too; storage.copy CEP wiring is separate.
Raw logs, every round, commands and hashes:
[Run128](../cloud/runs/2026-12-10-run128-release-blockers/).

## Run 127 (2026-12-09): storage copy and organisation rules

### Preparatory organisation rules primary storage

Source audit found `orgs.get/update` still reading/writing native AGENTS.md and
agent prompt assembly reading that same file. Metadata already used records,
so another database-connected home could read the organisation but miss its
instructions. This case adds `org_rules`, id and org tag equal to the org id,
through the existing record primary, replicas and outbox. Native copies remain.
The existing API member/admin checks are unchanged. Reads do not fall back to a
stale file during database outage. Rules and removal share one operation lock.
Native missing rule means empty; other native read errors propagate. The existing
256 KiB write limit is also checked when reading stored text.

Same Windows laptop as Run126: Ryzen7 7435HS, 25,439,199,232 bytes RAM,
RTX3050 A Laptop GPU (4,094MiB), Rust/Cargo1.94.1. Tests use process-isolated
homes, SQLite primary/replica files and a deliberately unavailable local plugin.
No model/provider/remote database was used; no owner home or8000 was used.

| Command/case | Passed | Failed | Existing ignored | Test seconds |
|---|---:|---:|---:|---:|
| Focused debug `memory::directory::rules_primary_tests::` | 1 | 0 | 0 | 0.78 |
| Focused debug `cep::methods::agents::org_rule_tests::` | 1 | 0 | 0 | 0.46 |
| `cargo test --release -p cluaiz-agents --lib memory:: -- --nocapture` | 88 | 0 | 1 | 5.30 |
| `cargo test --release -p cluaiz-api --lib` | 134 | 0 | 1 | 2.65 |

The data fixture uses six create/edit/delete/verify/files/outage phases over
homes A/B/C. It checks cross-home text and real replica content, empty clears,
invalid/missing ids, oversize rejection, deletion winning over stale native
text, no files-primary duplicate record and unchanged native bytes on failed
primary lookup. The prompt fixture uses two homes: it checks org-before-session
ordering without a native org file, hides a foreign-org envelope and rejects a
failed rule primary even when the parent session header remains locally readable.
No existing test assertion was removed or weakened. The two ignored cases remain
the existing million-event scale and session-token persistence tests.

`cargo build -p cmd` passed2m01s. Live isolated8011 OpenRPC check matched177
methods including16 automations; no method/param metadata changed. Clippy with
`-D warnings` reports unchanged core/units.rs39 manual_is_multiple_of,
llama/build.rs246 cloned_ref_to_slice_refs,398 deprecated cc::Tool::env and
cep/envelope.rs67 result_large_err. Those files match the source base; no warning
was hidden. Independent source review found no P1/P2; reviewer ran no tests.

Database/native writes remain separate steps, and a later error is returned
without rollback. No migration, extra queue, auth/defaults/version change or
push. Storage.copy record/native round trips are not implemented by this
preparatory case. No actual model received these instructions in this run.
Source base, hashes and raw commands/output: [run127](../cloud/runs/2026-12-09-run127-storage-copy/).

### Offline named-backend record copy primitive

This case uses the same Run127 Windows machine and software setup above, with
an isolated home and named files -> SQLite -> named files. No remote database,
model, provider key or live CEP copy was used. Existing Backend record methods
carry all12 Engine kinds, including organisation rules and the note sequence.
Bodies and unknown envelope fields survive the round trip; repeated copies
replace ids. Invalid envelope identity/shape and malformed counters fail.
For idle stores, note sequence5 copied over100 remains100, then101 becomes101.
Source and target writers must be stopped throughout, including other processes
and direct backend clients. Read-back is not a distributed transaction or atomic
counter update. An error may leave earlier target writes; no rollback is claimed.

`cargo test -p cluaiz-agents --lib memory::backends::records::copy_tests:: -- --nocapture`
passed3, failed0 in1.38s. `cargo test --release -p cluaiz-agents --lib memory::`
passed91, failed0, with1 existing ignored scale test in5.71s. The first sandbox
attempt had plugin/outbox failures and waited in a local fixture accept; it was
aborted. The unchanged full suite passed with loopback permission. `cargo build
-p cmd` passed3m16s. Clippy `-D warnings` stopped at unchanged
cep/src/envelope.rs67 result_large_err and engine/core/src/units.rs39
manual_is_multiple_of; no warning or assertion was suppressed.

Code gate passed; stub scan found no patterns. Independent review approved this
offline primitive after the writer precondition was made explicit. Native owner
adapters and CEP integration remain outside this case. Source/binary hashes and
raw output are in `record-copy-setup.json` and `record-copy-*.txt` in the Run127
folder linked above. No push.

### Native note snapshot and merge

Same Run127 Windows machine/toolchain above. Two new native-note fixtures run
in isolated child homes. SQLite is deliberately the configured primary while
native snapshots and merges read/write their explicit files. No model, provider,
remote database or CEP copy is used. The new methods hold their instance note
lock; all other writers, including other processes, must be stopped by callers.

The final `cargo test --release -p cluaiz-agents --lib memory::` passed93,
failed0, with1 existing ignored scale test in5.37s. This includes both strengthened
new fixtures. They cover deleted id2 remaining reserved, target-only id100,
same-id content replacement, repeated merges, and next allocation n:101. Invalid
ids, empty/invalid sequence, malformed JSON and a directory in place of a notes
file return errors. A blocked sequence-temp write never publishes target notes.
Earlier focused debug fixtures passed2/0 in2.47s before these final assertions
were added. The first fixture compile used the wrong add() return shape; this was
corrected without weakening assertions; its compiler output is retained.

`cargo build -p cmd` passed1m53s. Code/writing gates passed; scoped stub scan
found no patterns. Clippy remains blocked by unchanged cep/envelope.rs67 and
core/units.rs39, with no suppression. Independent source and strengthened-test
review found no P1/P2 under the idle-writer contract.

Native writes now reserve the sequence before replacing notes. A later failure
can leave the old notes and a higher reserved counter; no rollback or power-loss
durability is claimed. Failure after reservation, other operating systems and
caller/CEP integration were not tested. Raw `native-notes-*.txt` and source/binary
hashes in `native-notes-setup.json` are in Run127 linked above. No push.

### Native users, organisations and rules

Same Run127 Windows machine/toolchain above. Explicit native directory helpers
run in isolated child homes with SQLite configured as primary. They copy user,
organisation and rule files between two native roots, preserve exact JSON bytes
and extra fields, and leave the configured database untouched. Rule metadata is
required before rules are imported; an absent source rule exports empty text to
clear an existing target rule. No generic file-record fallback is used.

`cargo test -p cluaiz-agents --lib memory::directory::copy_tests:: -- --nocapture`
passed2, failed0 in1.25s. `cargo test --release -p cluaiz-agents --lib memory::`
passed95, failed0, with1 existing ignored scale test in21.78s. The fixtures also
reject invalid path/id/tag, mismatched or malformed metadata, oversized rules,
orphan rules and unsupported kinds. `cargo build -p cmd` passed7m09s. These are
correctness runs; their wall times are not a controlled performance comparison.

Code/writing gates passed; scoped stub scan found no patterns. Independent source
review found no P1/P2 under the idle-writer contract. Clippy remains blocked by
unchanged cep/envelope.rs67 and core/units.rs39; no warning or assertion was
suppressed. There were no model/provider/remote-database calls or push.

The operation requires all other writers to be stopped. File writes replace one
file at a time; no whole-copy rollback, crash durability or concurrent-writer
safety is claimed. Write/rename failure injection, other operating systems and
CEP integration are not covered. Raw `native-directory-*.txt`, source and built
CLI hashes in `native-directory-setup.json` are in Run127 linked above.

### Native activity snapshot and merge

Same Run127 Windows machine/toolchain above; isolated child homes, configured
SQLite primary and explicit source/target activity files. Native copy leaves
database records untouched. It validates ids, organisation text, timestamps and
day/month paths; rejects duplicate ids; merges by id while retaining target-only
records; rewrites moved-date day files and rebuilds month/all-time totals.

| Command/case | Passed | Failed | Existing ignored | Seconds |
|---|---:|---:|---:|---:|
| Focused corrected native activity fixtures | 3 | 0 | 0 | 0.31 |
| First full release memory suite | 97 | 1 | 1 | 5.29 |
| Unchanged isolated SQL two-writer recheck | 1 | 0 | 0 | 0.75 |
| Unchanged full release memory recheck | 98 | 0 | 1 | 20.21 |

Commands: `cargo test -p cluaiz-agents --lib memory::activity::copy_tests:: -- --nocapture`,
`cargo test --release -p cluaiz-agents --lib memory::`, and the exact isolated
`memory::backends::sql::tests::test_two_writers_on_one_database_keep_every_event_once`
filter with `-- --exact --nocapture`. Build `cargo build -p cmd` passed1m18s.
These are correctness runs, not a controlled time comparison.

The first full suite failed the unchanged SQL concurrent-writer test: UNIQUE
cluaiz_events.session_id,cluaiz_events.seq escaped the bounded append retries,
then append/join unwraps failed. The classifier matches that error and the existing
loop allows8 attempts. Exact thread interleaving was not recorded. Isolated and
full unchanged rechecks passed. This is retained as an unfixed investigation;
no SQL retries, assertions, scheduling or suite exclusions were changed.

Initial two native fixtures passed2/0(.38s). Added negative cases then exposed
lexical timestamp order and arithmetic overflow in one pre-fix run. The correction
sorts parsed instants and checks whole-copy nonnegative sums before file writes;
month/day/group sums are bounded subsets. First/last use sorted endpoints while
original timestamp text and extra fields are kept. Unchanged new assertions now
pass, including offsets/fractions, unchanged bytes on overflow, moved dates,
idempotent successful merge, target-only records and corrupt input rejection.

Code/writing gates and scoped stub scan passed. Independent correction review
found no remaining P1/P2 within idle-writer scope. Clippy remains blocked by
unchanged cep/envelope.rs67 and core/units.rs39. No model/provider/remote database
or push. Other writers must be stopped. Partial file replacements have no rollback;
crash/write-failure recovery, hostile filesystem links, other OS and CEP integration
are not established. Raw `native-activity-*.txt` plus source/debug CLI hashes in
`native-activity-setup.json` are in Run127 linked above.

### Native agent definition inventory and import

Same Run127 Windows machine/toolchain above. Isolated child homes combine native
session headers with agents/runs folder traversal. Four definitions cover an
ordinary agent, a headerless nested agent, a child of a headerless run, and a
hashed logical id with its child header. Exact AGENT.md bytes and extra front
matter survive removal/import and repeated successful import while SQLite is
configured as primary; the database record table remains empty.

`cargo test -p cluaiz-agents --lib memory::agents::copy_tests:: -- --nocapture`
passed2, failed0 in0.28s. `cargo test --release -p cluaiz-agents --lib memory::`
passed100, failed0, with1 existing ignored scale test in5.54s. Build
`cargo build -p cmd` passed2m33s. These are correctness runs, not time comparisons.
Initial two fixtures passed2/0(.52s); the strengthened missing-run-header case
then failed once before correction. Import ancestor lookup now traverses both
agents and runs, checking the nearest available header first; unchanged strengthened
assertions pass in the final focused and full suites.

Successful public agents.set creates its child session header even before a run;
lower-level save or a partial operation can lack it. A hashed definition without
a recoverable logical id explicitly fails inventory. Foreign organisation tags,
wrong definition names, missing parent metadata and invalid front matter also
fail; the tested rejected imports preserve existing text. No path-format change,
migration or fallback to generic duplicate file records was added.

Code/writing gates passed; scoped stub scan found no patterns. Independent
source/correction review found no remaining P1/P2 under the stopped-writers
contract. Clippy remains blocked by unchanged cep/envelope.rs67 and core/units.rs39.
The earlier Run127 SQL concurrency failure remains an open investigation even
though this full suite passed it. No model/provider/remote database or push.
Crash/write-failure recovery, hostile links, concurrent/distributed writers,
other operating systems and CEP integration are outside this case. Raw
`native-agents-*.txt` and source/debug CLI hashes in `native-agents-setup.json`
are in Run127 linked above.

### Native project metadata: initial rejected gate (2026-12-10)

This retained failure explains the separate blocker fixes. Run128 above is the
current acceptance result: three whole-crate release rounds without failures.

Run127 continued on10December on the same Windows machine/toolchain above.
Source is 2c05c3af plus uncommitted project codec/test/README changes. Explicit
native metadata snapshot/import preserves raw JSON and matching active/removed
target folders without copying user working files or writing configured stores.
At that point the source was not accepted for commit.

| Check | Passed | Failed | Existing ignored | Seconds |
|---|---:|---:|---:|---:|
| Earlier focused project fixtures | 2 | 0 | 0 | 0.40 |
| First full agents library | 282 | 2 | 3 | 19.95 |
| Isolated sandbox, created own home | 1 | 0 | 0 | 0.00 |
| Isolated terminal timeout | 1 | 0 | 0 | 1.58 |
| Separate release memory filter | 100 | 0 | 1 | 5.14 |
| Full crate recheck, created own home | 282 | 2 | 3 | 31.00 |

Commands: `cargo test --release -p cluaiz-agents`,
`cargo test --release -p cluaiz-agents --lib memory::`, and exact execution
case filters in raw logs. Build `cargo build -p cmd` passed3m47s. Earlier focused
results precede strengthened relative linked-path, duplicate removed-id and
corrupt removed-target assertions. Both strengthened project tests passed in
both full library runs; that does not make the whole crate pass.

First full failures: os_sandbox.rs660 expected sh/none but got bubblewrap, and
terminal_runner.rs412 saw exit1,empty stdout/stderr,1775ms instead of before.
The first own home was absent after the run. Both cases passed unchanged in
isolation after explicitly creating another own home. Second full run created
its home and passed the sandbox case, but terminal failed again(1765ms) and
sql.rs407/413 failed UNIQUE(session_id,seq)/join. Execution and SQL/backend files
match source base; no baseline checkout suite was run. Exact contention and
terminal-startup causes remain unresolved.

No assertions,1s timeout, retry counts, default parallelism or suite membership
were changed. Repeated failures triggered the owner's2x stop rule; no third
retry/speculative fix. Cargo stopped at the library gate; MCP integration and
doctests were not reached. Earlier A3 checks used the memory filter; the plan's
whole-crate requirement has now been attempted and remains unmet.

Initial status: REJECTED for acceptance; project source was uncommitted. Independent
source/strengthened-test review approved only the scoped codec. Code/writing
scans and stub scan pass but cannot override failed tests. Clippy remains blocked
by unchanged cep/envelope.rs67 and core/units.rs39. Fresh-context root-cause work
is required. No model/provider/remote database, auth/default/port change or push.
No crash/write-failure, other OS or CEP integration proof. Raw native-projects
logs and uncommitted source/debug CLI hashes in native-projects-setup.json are
in Run127 linked above.

## Run 126 (2026-12-09): prompt override primary storage

### A2a read callback contract

The core prompt store accepts an `OverrideStore` callback without depending on
agents or a database crate. The callback distinguishes native selection, an
empty primary record and a primary override. `get_checked` propagates a primary
read error; the existing model-rendering path logs the error and uses an embedded
default rather than stale native text. No agents adapter or write/history wiring
is registered by this piece.

Same Windows laptop as Run125: Ryzen7 7435HS, 25,439,199,232 bytes RAM,
RTX3050 A Laptop GPU with4,094MiB VRAM, Rust/Cargo1.94.1. No model, provider,
HTTP server or database was used. Tests use unique temporary directories and an
in-process callback fixture. `CLUAIZ_HOME` was isolated; owner home and8000 were
not used. Source base and executable SHA are in setup.json.

`cargo test --release -p cluaiz-core --lib prompts::` passed6, failed0 (0.07s).
`cargo test --release -p cluaiz-core` passed72, failed0 (0.08s). The two new
tests check empty-primary precedence over a stale native override, database
text, failed reads, unknown IDs and native selection. Original assertions stay.
`cargo build -p cmd` passed2m46s. Clippy with `-D warnings` is blocked by
unchanged engine/core/src/units.rs:39 manual_is_multiple_of. No suppression.
Code and writing gates pass; required scoped stub helper found no patterns.
Independent read-only review approved after removing a README claim ahead of
the implementation. The reviewer did not execute the tests.

Not covered: database CRUD, reset/history parity, agents startup registration,
cross-home reads, unavailable real stores or storage.copy. Those are subsequent
pieces. No auth, defaults, migration, extra queue or public API change; no push.

Raw commands/output: [run126](../cloud/runs/2026-12-09-run126-prompts-primary/).

### A2b write/reset/history callback

Set/reset retain one mutex through the read, archive, native write and callback
save. A primary record retains current text and the newest20 replacements;
reset clears current text and preserves history. Reads use the primary even if
the native file is stale. Primary load failure prevents a native mutation.
Callback save failure is returned after a native change; this is a partial
write, not a transaction. Strict list/history return load errors.

The new literal-front-matter regression failed on the first implementation:
native history returned `body` for `---\nname: literal\n---\nbody`. Archiving now
reuses the normal prompt-file wrapper, preserving all user text. The exact same
assertion passes in the final full suite. A separate negative test checks set
and reset return callback save errors while reporting their native side effects.
Original tests/assertions were retained.

Final `cargo test --release -p cluaiz-core`:75 passed,0 failed (0.27s).
Final `cargo build -p cmd`:PASS2m07s. Same machine and isolated setup as A2a,
no model/database/HTTP server. Clippy still stops at unchanged units.rs39.
Code gate PASS. Independent source recheck approved the wrapper correction and
save-error assertions; reviewer did not execute tests. No database adapter or
CEP wiring yet. No auth/defaults/migration/queue change and no push.
Raw proof: `front-matter-before.txt`, `core-verified-8b.txt`,
`build-verified-8b.txt` in run126. Superseded intermediate successful logs stay
in ignored local backups; the failed regression is retained to explain the fix.

### A2c database bridge and CEP errors

The agents callback uses the existing record primary, replicas and outbox.
`prompt` keys are `<Engine owner working org>/<prompt id>`; the public id is
unchanged. These remain shared Engine instructions, as native prompts were;
this adds no caller-private prompt settings or new authorisation rule. A record
contains optional current text and the newest20 replacements. Reset clears the
override but keeps history. Files-primary writes use native files plus replicas
without adding duplicate generic file records. Core validates stored lengths.

The process-isolated SQLite fixture runs create/edit/reset/negative/files phases
across homes A/B/C. It checks another home reads current text and history without
a native copy, reset wins over stale native text, Engine working-org namespaces,
malformed bodies, unavailable primary, mismatched home, unchanged native bytes
on failed reads, real replica text and absence of duplicate file records.
The focused fixture passed1/1 (3.23s); the final full memory suite includes the
stronger replica assertions after flushing the existing outbox.

Final commands and raw results:

| Command | Passed | Failed | Existing ignored | Test seconds |
|---|---:|---:|---:|---:|
| `cargo test --release -p cluaiz-core` | 76 | 0 | 0 | 0.83 |
| `cargo test --release -p cluaiz-agents --lib memory:: -- --nocapture` | 87 | 0 | 1 | 4.91 |
| `cargo test --release -p cluaiz-api --lib` | 133 | 0 | 1 | 0.41 |
| `cargo test --release -p cluaiz-api --test cep_prompt_storage` | 1 | 0 | 0 | 4.69 |
| `cargo test --release -p cluaiz-api --test cep_docs` (check-only after refresh) | 1 | 0 | 0 | 0.57 |

The API fixture uses the real router in an isolated subprocess, without opening
a server port. It checks get/set/reset/history, invalid empty text, unknown ids
and all five methods returning `prompt_not_read` during primary outage. The two
existing ignored tests are the million-event scale test and session-token
persistence test. No existing assertion was removed or weakened.

The first new fixture compile failed because two test assignments supplied a
string to `Option<String>`; both now use Some. The docs check initially reported
only the generated system category index as stale. The existing registry-based
generator refreshed its two storage sync summaries; the check-only rerun passed.
Live `rpc.discover` on the test-owned Engine/home/8011 generated OpenRPC and a
second live read matched177 methods, including16 automations. Semantic changes
are the five prompt error descriptors and two previously stale storage sync
descriptors, with no added/removed methods. The docs index has336 files and no
missing metadata. Build `cargo build -p cmd` passed3m26s. Cargo compile elapsed
times include build-lock waits; this run makes no inference-speed claim.

Clippy with `-D warnings` is blocked by unchanged llama/build.rs246/398 and
core/units.rs39. No warning suppression. Independent read-only source/artifact
reviews found no remaining concrete P1/P2. Scoped code gates passed for code
pieces and writing gates for reference/registry/index pieces; the checker was
not changed. An initial code-mode call on docs-only pieces found no code diff;
those pieces use their writing cycle. Required stub scan found no patterns.

Same laptop as A2a; no model/provider, remote database or owner home/server used.
No new queue, migration, auth/defaults change or push. Other API integration
targets, per-caller private prompts and native record storage.copy round trips
are not covered. A1 remains held; A3 copy and A4-A8 remain to do. Scripts,
source hashes, executable hash and raw output are in the linked run126 folder.

## Run 125 (2026-12-09): automation definitions and run state

This review piece connects Automation's existing RunStore to the Engine record
layer, then uses it for definitions, settings, previous values, idempotency outputs,
trigger counters, schedule cursors, poll baselines and dedupe keys. Native project files remain;
database-primary reads use the database and return errors rather than stale files.
The body is the unchanged JSON/YAML text. Keys include project and working org,
so switching org cannot overwrite or delete a hidden row with the same name.
No new Backend, queue, migration or version-check protocol was added.

Base `22e5f62f` plus the commit7 review pieces, whose source trees and proof
are listed in setup.json. Same laptop as run 124:
Windows 11 Home Single Language 10.0.26300, Ryzen 7 7435HS, 25,439,199,232 bytes
physical RAM, RTX 3050 A Laptop GPU (4,094 MiB VRAM), Rust/Cargo 1.94.1. No
model, provider key or GPU inference. The live test used a unique `CLUAIZ_HOME`,
port 8011, existing auth defaults and only its generated local token, never printed.
It checked the port was free and stopped only its owned Engine. Other tests used
independent child homes and SQLite primary/replica files. No owner home or 8000.
No live Postgres/MySQL/Mongo run.

| Check | Passed | Failed | Test seconds |
|---|---:|---:|---:|
| Two-home record bridge | 1 | 0 | 3.7 |
| Host tests, including cross-home definition/state/run CRUD | 3 | 0 | 3.58 |
| Core unit tests | 73 | 0 | 0.16 |
| Core integration: docs / ease / power / runner | 1 / 6 / 20 / 20 | 0 | 1.06 / 0.01 / 5.76 / 0.99 |
| Live CEP races/delete plus clock-state recovery | 7 | 0 | recovery 29.32 |

Counts overlap. The host suite includes the bridge test. Builds used only
`cargo build -p cmd`: bridge 1m 27s, definitions 1m 04s.
Final build passed in 44.72 seconds. Final debug executable SHA-256: `871b8b687d58075e8186099c539e781a063544991a5c86c6fad5079813413957`.

Coverage: cross-home list/read/update/delete; unchanged YAML comments; alternate
format removal; native copies retained while database reads ignore stale native
content; settings permissions/enabled values; hidden-org filtering and org-switch
same-name put/delete isolation; malformed names/traversal; files-primary replicas
without duplicate generic native records; unavailable project store queues through
the existing outbox and recovers. An unavailable directory rejects a write because
the owning org cannot be established. The first outage fixture took down that
directory too; it was corrected to test both cases without weakening assertions.

The first source review found that individual locked methods did not protect API
checks together. The final guard covers existence/overwrite approval, permissions,
definition and settings writes. Enable/disable guard the full settings merge;
delete guards its checks, file removal and state forget. Inner helpers do not
reacquire the mutex; trigger restart awaits happen after the guard ends.

`api_races.py` sends two simultaneous `overwrite:false` creates: exactly one
succeeds and the other returns `automation_exists`. It then concurrently disables
two trigger IDs and checks both remain disabled, and deletes the automation and
checks the list is empty. All three cases passed once with files primary and once
with SQLite primary. The seventh live check covers clock state recovery. The host fixture also concurrently switches file formats.
Fresh read-only review found no remaining P1/P2 in this reviewed scope.

| Not covered by this piece | Next work |
|---|---|
| Restart then actual code-module execution after a project rename | Source path rebasing tested; live module/restart remains outside this run |
| Prompt overrides | Commit 8 hook registered by agents |
| Copying every native record kind between stores | Commit 9 and its round-trip tests |
| Separate Engines editing the same database at once | Existing last-write-wins behavior; no CAS claim |

Run state uses the same operation lock for the complete read/modify/write. A
primary read failure is an error rather than an empty previous/dedupe map. The
runner uses normal failure finalization, including masking task results, when
previous state cannot be read. Its regression checks zero main steps and a
masked returned input. Trigger clocks retain an error status and retry state
access after 30 seconds. Poll baseline and clearing its old error share one write.
A live directory-as-state-file fault recovered in 29.32 seconds after repair.

Run headers and events retain the existing session EventStore representation;
no second journal queue or record copy was added. Listing now queries configured
primaries, checks the run's org and session identity, and restores its project
route in another home. New run routing uses the resolved project ID even when
an existing automation parent has no project_id. The host test uses a project
primary different from the default, and checks cross-home run read/update/event
read/delete and unavailable-store errors. Registered database projects participate
in trigger discovery, in addition to native project settings.

The first reviewer found a secret-masking bypass in an early failure return;
it was replaced with normal finalization. The regression assertion first failed
to compile twice (missing enum import, then String versus enum); retries stopped
for a fresh review, which selected the existing AutomationError.is method.
The resulting 20-test power suite passed. Two further reviewed trigger recovery
risks and one project-routing risk were corrected and checked. No assertions
were removed or weakened. A sandbox-only loopback denial (Windows 10013) blocked
the first live attempt; the same isolated script passed outside that sandbox.

MCP tool-list extensions return a list only: unavailable automation offers are
logged and omitted, while direct calls and CEP return storage errors. Native and
database/replica writes retain the previously accepted partial-failure behavior;
there is no cross-store transaction claim. Native files remain shared project files.
The owner authorized local commits after independent review on 2026-12-09;
Claude review now occurs only on request.

Rerun with an isolated home: `cargo test --offline -p cluaiz-automation-host --lib
-- --nocapture` and `cargo test --offline -p cluaiz-automation --lib -- --nocapture`.
For the live test, build with `cargo build -p cmd`, ensure 8011 is free, then run
`python test/cloud/runs/2026-12-09-run125-automations-primary/api_races.py`.
The script retains its own temporary home outside git and stops only its server.

Raw logs, live script and setup: [run 125](../cloud/runs/2026-12-09-run125-automations-primary/).
No raw file exceeds 1 MB. No push.

### A0: project rename during an active automation

Owner authorized autonomous local commits after independent review, skipping A1
auth work. The live fixture first reproduced native run_not_found (nested native
headers omitted), then rename losing enabled state, previous values and history.
A separate database fixture ordering error selected an empty primary after
project creation; it now selects the primary first. No migration or native-data
fallback was added.

The native EventStore lists its supported agents/runs hierarchy from its own
configured root, including named file stores. Its focused test passed 1/1 in
0.91 seconds. Registered Automation state and run identity use the existing
project ID; native definition operations retain the Projects lock while resolving
the current folder. The local project file is only the physical locator, so
outbox writes still queue while the database is unavailable. Public run project
values remain paths. The existing header project_id retains internal identity;
no extra queue or public RunRecord field was added.

Final debug host suite: `3 passed; 0 failed`, 4.33 seconds. It retains all original
assertions and adds a Store surviving rename, native folder uniqueness, rebased
run module-folder location, unchanged run key and history after unlink. One new
path assertion initially compared different Windows separator spellings; it now
compares Path values with the same exact folder expectation.

`api_rename.py` passed 3 top-level cases: a default unregistered workspace run,
then an active-run rename with files primary and with SQLite primary. Both rename
cases report eight true checks: first run succeeds; old folder is absent;
definition stays enabled; second run reads previous value1 and succeeds;
first run is listed under the current folder; own emit/completion events do not
start another run; the other automation receives both events and succeeds twice;
and the old folder stays absent after completion. Second output is exactly
`{"was":1,"changed":true}`. The original race/clock suite was recorded separately;
its script shares startup/auth/cleanup with this probe.

Build command `cargo build -p cmd` passed in 1m 04s. Release core suites passed 73 + 1 + 6 + 20 + 20. Automation core clippy with
`-D warnings` passed in 26.36 seconds. Combined host/agents clippy stopped at
pre-existing llama build-script lints: build.rs246 cloned_ref_to_slice_refs and
build.rs398 deprecated cc::Tool::env; both lines match base HEAD. No warning
suppression or unrelated build-script fix was applied. Release host passed3/3 (7.36s), and final full release memory passed86, failed0,
with1 existing ignored stress test (4.85s). Agents-only clippy additionally
stopped at unchanged engine/core/src/units.rs39 manual_is_multiple_of. Independent source review found
no remaining concrete P1/P2 in this A0 scope and read the passing raw rename log;
it did not run the tests itself. No push, auth change, live remote database or
actual code-module execution through a restart. Same laptop and isolation as
above. Commit7 is split into independently reviewed pieces within the owner's
150 non-test changed-line limit, counting both additions and deletions.

Rerun: `python test/cloud/runs/2026-12-09-run125-automations-primary/api_rename.py`
after `cargo build -p cmd`, with port8011 free. The script owns its isolated home
and stops only its own Engine. Raw output is `rename-after.txt`.

### A0 release memory regression

Release host passed 3/3 in 7.36 seconds after native compilation outside the
sandbox. The initial full release memory run reported 84 passed, 1 failed and
1 existing ignored test (5.18 seconds): outbox conformance expected deleted
files >=1. A deterministic regression pauses the existing sender, proves the
remote is empty and local read contains one event, and reproduces the same
files=0 failure on the unchanged deletion implementation.

Outbox deletion removed its local queue but returned only the remote count.
The fix counts actual local queue files/bytes removed, then adds the remote
report, preserving filesystem and remote errors. It does not force a flush,
create another queue, change the conformance assertion or synthesize a count.
The new test also checks the deleted log is empty and recreates at seq1.
Focused queued-only regression passed1/1 (0.04s). The final full release
memory suite outside the sandbox passed86, failed0, ignored1 (4.85s), including
the unchanged outbox conformance assertion. An intermediate sandbox run could
not connect to local plugin test servers and was stopped without skipping tests.
A final complete live suite passed10 cases on the final debug executable; clock
recovery29.09s. Build passed1m57s. Final debug SHA-256: `c34ea88beda4e44aab79303b854fade0edc9fe9f2db21b9607d53d0a8dff803d`.


Final per-piece code gates: nine PASS, three raw REJECTED alerts retained without
changing the checker or assertions. 7g flags the existing memory/store.rs file
length (987 physical lines; owner accepted the pre-existing alert below about
1,000). 7i flags core/store.rs:223 test-only `expect`. 7k flags outbox.rs:675-679,
682 and 684 test-only `unwrap`s. The owner's plan section 4 explicitly requires
listing these false positives. See `cycle-gates-a0.txt`. README/benchmark writing
gate passed; the required scoped stub helper found no patterns. Independent
review and passing release tests are separate from these raw gate results.

## Run 124 (2026-12-08): projects and project memory

Completed 2026-12-09 after the owner's lock/retry review. Project metadata and
confirmed facts retain native files and use the configured primary, replicas and
existing outbox. Database-primary reads use the stored bodies and report errors
instead of falling back to stale native facts. No import, migration or old-record
cleanup was added. Commit 5 is `f1eef5ed`; the source trees for the separate
6a/6b commits are recorded in `setup.json`.

Windows 11 Home Single Language 10.0.26300, Ryzen 7 7435HS, 25,439,199,232 bytes
physical RAM, RTX 3050 A Laptop GPU with 4,094 MiB VRAM, Rust/Cargo 1.94.1.
No model, provider or GPU inference was used. Tests used unique `CLUAIZ_HOME`
values, local SQLite primaries/replicas and synthetic local plugin servers.
No Engine HTTP server, owner home, port 8000 or live remote SQL/Mongo server run.

| Check | Passed | Failed | Ignored | Test seconds |
|---|---:|---:|---:|---:|
| 6a project-only tree: workspace suite | 20 | 0 | 0 | 16.58 |
| 6b full workspace suite | 25 | 0 | 0 | 5.01 |
| Memory regression | 84 | 0 | 1 | 29.12 |
| CEP failed-primary guard | 1 | 0 | 0 | 0.0 |
| Agent-tool depth checks | 2 | 0 | 0 | 0.0 |

Counts overlap and must not be added. The existing million-event test remained
ignored. `cargo build -p cmd` passed for 6a in 2m 47s and for 6b in
1m 50s. The final binary SHA-256 is `5d80e20760e866bd5d4099dcce9384819b75ca001b3012920c247edefce4d0d9`.

One process-local lock covers complete project operations (lookup, revision
check, rename, database/replica write, native metadata). Workspace scans and fact
save/forget share it. Locked helpers never reacquire it. Memory writes resolve
the current project folder again, so a workspace captured before rename does
not recreate the old folder. Linked projects retain their private agent folder.
The same existing record/outbox paths are reused; no second queue or database
version protocol was added.

The three owner-requested risk tests run in child processes with both files and
SQLite primaries, each with a SQLite replica:

| Risk | Regression check |
|---|---|
| Two requests edit one project revision | Barrier-coordinated updates: one succeeds, one reports stale; revision and name match the winner |
| Two requests create one fact name | One succeeds, one reports `already exists`; exactly one fact and its native body match the winner |
| Rename races with reads | 32 renames and 64 repeated reads leave one folder/locator and retain the user file; a second case also saves 16 facts through a pre-rename workspace and checks every native fact file |

Other cases: two homes sharing SQLite; primary/replica equality; immutable-id
folder location; occupied-folder metadata and user-file retention; eight first
readers selecting one locator; stale native facts; explicit replacement and
created-time preservation; deletion; 60-character name duplicate rejection;
org/project filters; malformed/traversal data; unavailable stores and outbox
recovery; files-primary replicas without duplicate generic native records; Git
subdirectory linked scopes and private linked-home fact replace/read/delete.
Default-workspace refresh inside an enclosing Git repository retains its original
Cluaiz-home boundary: save/read/delete stay inside that workspace.

Separate Engine processes editing one project on one database remain **last write
wins**, as requested by the owner. The lock coordinates requests in one Engine.
Revision checking at the database write was not added. A later replica/native
file error can leave earlier record writes committed; the accepted ordering and
outbox behavior are documented, with no cross-store transaction claim.

The code gate still reports the known existing preflight file length. Its other
alert quotes `assert!(schema(deep).is_none());`; the current test retains
`assert!(schema(deep)?.is_none());` and returns `Result`, preserving the same
assertion while propagating errors. The owner explicitly required showing this
line and keeping all assertions. The prerequisite correction is in 6a so that
API tests compile independently. No assert was removed or weakened. A distinct
fact in the older test now supplies its distinct name explicitly; its original
path and delete assertions remain and a duplicate-name rejection was added.

Fresh read-only review found no remaining P1/P2 in the operation lock, linked
refresh or split packaging. Writing/diff/stub checks are recorded alongside the
local ignored review diffs in `.agent/backups/database-parity-commit6/`.
The gate's alerts were not suppressed. Earlier sandbox socket error 10013 and
test compilation failures remain in their raw logs; the isolated final runs
passed without weakening checks. The documentation-index command found existing
method ordering drift; its unrelated reorder was inspected and restored.

Rerun: `test/cloud/runs/2026-12-08-run124-projects-primary/run.ps1 -Build`.
The memory regression needs local socket access for its synthetic plugin tests.
No live CEP/model chat, multiple-Engine atomicity or remote-database acceptance
is claimed. No push was performed.

Raw logs, rerun script and setup: [run 124](../cloud/runs/2026-12-08-run124-projects-primary/).
No raw file exceeds 1 MB.

## Run 123 (2026-12-08): agent definitions and native records

The focused agent suite reported `3 passed; 0 failed` in 3.30 seconds. The final
memory suite reported `83 passed; 0 failed; 1 ignored` in 24.99 seconds: 84 tests
run and 177 filtered out. The existing million-event scale test stayed ignored.

Base `2ef00857` plus uncommitted agent-definition and native-record changes.
Same Windows 11, Ryzen 7 7435HS, 25,439,199,232-byte physical RAM machine and
Rust/Cargo 1.94.1 as run 122. Tests used isolated `CLUAIZ_HOME` values and local
SQLite databases. No HTTP server, model run, provider key or GPU inference was used.
The final `cargo build -p cmd` exited 0 in 1 minute 12 seconds. Raw build output
and the resulting debug executable's SHA-256 are recorded in the run folder.

One test used sequential homes A/B sharing SQLite: create definitions containing
all YAML fields and instructions; read and edit them from B without local AGENT.md;
read those edits in A; delete a nested definition tree and a parent session's
definitions; confirm B ignores a stale local file. Direct-child and nested-child
lists are separate. Another organisation's record and another session's agent
stay out of the requested list. A session override uses a second SQLite store;
an unrelated offline session store does not break a scoped list. Malformed text,
a stored name differing from its id, traversal paths, missing definitions and an
unavailable primary exercise error/absence boundaries.

The native-file test establishes that notes and agent definitions create no
generic records in builtin files primary. With SQLite as a replica, note values,
sequence metadata and agent definitions still arrive; pin changes and deletions
arrive too. A deliberately unusable replica causes add/forget errors before the
native notes file is replaced. Restoring the replica and retrying delivers the
write and deletion. Native-only agent paths longer than 255 bytes remain usable
without record destinations; a long id with a destination is rejected before
the native definition file is created.

Independent review found two issues in the initial diff: committing native notes
before a failed replica enqueue could hide the needed retry, and validating record
id length after native agent save could strand a long definition. Notes now queue
replicas before replacing their native file; save validates required destinations
before native side effects. The follow-up source review reported no remaining
P1/P2 finding. No second queue, migration or cleanup of older duplicate records
was added. Database-primary writes retain the existing primary-first partial-error
behaviour; native notes require successful replica enqueue before the file commit.

Rerun from the repository:

```powershell
./test/cloud/runs/2026-12-08-run123-agents-primary/run.ps1
```

The full code gate reports only the pre-existing preflight.rs length (1,984 lines
before and after). The diff has 135 gate-counted non-test added lines; no gate
threshold was changed. Writing and whitespace checks pass. Claude review is
pending. Live server databases, CEP HTTP access/deletion, actual agent inference,
concurrent Engine writers and other operating systems were not exercised.

Raw output, setup and rerun script:
[`2026-12-08-run123-agents-primary/`](../cloud/runs/2026-12-08-run123-agents-primary/).

## Run 122 (2026-12-08): notes primary

The focused notes suite reported `8 passed; 0 failed` in 4.83 seconds. The final
memory suite reported `81 passed; 0 failed; 1 ignored` in 20.72 seconds: 82 tests
run, 177 filtered out. The existing million-event scale test stayed ignored.

Base commit `2c5f349c` plus uncommitted notes-primary changes. Same Windows 11,
Ryzen 7 7435HS, 25,439,199,232-byte physical RAM machine and Rust/Cargo 1.94.1 as
run 121. Tests used isolated `CLUAIZ_HOME` values, local SQLite primary/replica
databases and sequential child homes A/B. No HTTP server, model, provider keys or
GPU inference were used.
The final `cargo build -p cmd` exited 0 in 50.21 seconds. Its raw output and the
resulting debug binary's SHA-256 are recorded with the run setup.

The six existing local note tests retained their assertions. A test-only wrapper
fails on the new `Result` errors before returning the list expected by those
assertions. The database test covers create/read/replace, confirmation and forget
proposals, pin changes, retained history and pruning, project-fact movement,
application-user and scope helpers, deletion through an empty store, and continued
numbering (`n:5` after deleting all earlier notes). Both SQLite destinations have
equal note records at successful phase boundaries. Malformed note JSON, invalid
or exhausted sequence metadata and unavailable primary reads/mutations return errors.

The other database test creates SQLite triggers that reject the replacement or
confirmed-proposal insert. A direct primary read checks the original remains
live. Dropping the trigger and reopening the configured stores lets the same
outbox finish, leaving one live replacement. An independent source review found
the initial retirement-first ordering; changed live/proposed records now precede
dead versions and deletions. The follow-up source review reported no further
blocking finding. This does not establish transaction atomicity: interrupted
mutations can temporarily retain both versions.

Writers wait for the existing outbox to deliver before a second home reads.
Simultaneous Engine writers and a cross-process atomic note-number allocator were
not tested; the existing Backend contract has no atomic increment. Reads during
primary failure return errors rather than consulting a stale local note file.
No data import or storage.copy implementation is included in this piece.

Rerun from the repository:

```powershell
./test/cloud/runs/2026-12-08-run122-notes-primary/run.ps1
```

The full code gate reports only pre-existing file-length alerts: preflight.rs
has 1,984 lines before and after this change; recall.rs has 933 before and after.
Writing gate and whitespace checks pass. No gate thresholds were changed. Claude
review and owner acceptance of this piece remain pending. Live server databases,
CEP/chat HTTP behaviour and other operating systems were not exercised.

Raw output, exact setup and rerun script:
[`2026-12-08-run122-notes-primary/`](../cloud/runs/2026-12-08-run122-notes-primary/).

## Run 121 (2026-12-08): directory and activity primary reads

The final local memory suite reported `79 passed; 0 failed; 1 ignored` in 15.56
seconds. The harness ran 80 tests and filtered out 177. The existing million-event
scale test stayed ignored. This supersedes run 120's local suite count; run 120
retains the evidence for the separately reviewed record-layer implementation.

Base commit: `1ab7f6a5`, after outbox commit `82fa7a18`, plus the uncommitted
primary-read changes. Setup is the same Windows 11 / Ryzen 7 7435HS / 25,439,199,232
bytes physical RAM machine recorded in run 120, with Rust/Cargo 1.94.1. No model,
provider key, HTTP server or GPU inference was used. Every test process used an
isolated `CLUAIZ_HOME`; child homes A and B shared one SQLite database.
The final `cargo build -p cmd` exited 0 in 1 minute 4 seconds. Code and writing
cycle gates passed; the binary hash and exact setup are in the run's `setup.json`.

Directory phases: create users and organisations in A; read membership, viewer
permissions, profile selection and missing ids in B; edit the profile and mark
deletion in B; observe the edit and remove the organisation in A; confirm B ignores
its stale local organisation file. Malformed stored JSON returns errors. With an
unreachable primary, directory reads and initialization return errors, and
organisation-based access checks deny access. Existing session-header owner rules
remain in place.

Activity phases: write events in A; read sorted day lines, month/overview totals
and scoped usage in B without local day files; rebuild totals twice; replace and
delete records; observe those changes in A despite stale local logs. Malformed
JSON, invalid timestamps and an unavailable primary return errors. An invalid
timestamp is rejected before rebuild derives a local month path.

Each successful writer phase reads its configured store before exiting, which
flushes the existing outbox and propagates delivery errors. This tests cross-home
visibility after delivery, not immediate cross-home visibility of queued writes.
The initial fixture exited with queued organisation writes; SQLite inspection
showed personal organisations stored and team/private organisations still in A's
queue. The fixture now waits for delivery. Production queue semantics were not
changed.

Rerun from the Engine repository:

```powershell
./test/cloud/runs/2026-12-08-run121-directory-primary/run.ps1
```

This run does not establish live Postgres, MySQL, MongoDB or S3 behaviour. Their
environment-dependent test functions can return without a connection. It also
does not establish CEP HTTP behaviour, other operating systems, or the remaining
database-parity domains. A requested fresh-context review could not complete
because the reviewer hit its usage limit. Claude review remains pending.

Raw logs, setup and rerun script:
[`2026-12-08-run121-directory-primary/`](../cloud/runs/2026-12-08-run121-directory-primary/).

## Run 120 (2026-12-08): record layer and outbox

The local memory suite reported `77 passed; 0 failed; 1 ignored` in 9.44 seconds.
It exercised the record bridge, SQLite primary and replica routing, files CRUD,
organisation filtering, stale-primary exclusion, and malformed-envelope errors.
Outbox regressions covered a database unavailable before the first write, reopen
and ordered replay, large bodies, writes during a paused remote send, metadata
failure, recovery without readable session metadata after reopening, concurrent
handles, and refusal of internal queue session identifiers.
The directory regression retried user initialization after a failed personal-org write.

Setup: Windows 11 Home Single Language 10.0.26300; AMD Ryzen 7 7435HS;
25,439,199,232 bytes reported physical RAM; NVIDIA GeForce RTX 3050 A Laptop GPU,
4,094 MiB VRAM. These storage tests use no model or GPU inference. Rust and Cargo
1.94.1; Engine base `2da922bb` with the uncommitted database-parity record-layer
changes. Each environment-sensitive test used an isolated child-process
`CLUAIZ_HOME`; no Engine HTTP server was started.

Command from the Engine repository:

```powershell
./test/cloud/runs/2026-12-08-run120-record-layer/run.ps1
```

The harness ran 78 tests, with 177 tests filtered out. The million-event scale test
was already ignored and was not run. Server-URL-dependent tests may return without
connecting when their environment variables are absent; their harness result is
not evidence of live Postgres, MySQL, MongoDB or S3 testing. This run does not prove
database reads through every domain API, two-Engine visibility, or storage.copy;
those remain separate steps in the database-parity plan. Duration is a single
functional test run, not a performance comparison.

`cargo build -p cmd` exited 0. `build.txt` includes the initial native compilation;
`build-final.txt` verifies the latest source after the metadata recovery change.
The resulting debug executable's SHA-256 is recorded in `setup.json` with the setup.

Raw output and rerun script:
[`2026-12-08-run120-record-layer/`](../cloud/runs/2026-12-08-run120-record-layer/).

<a id="run-101"></a>

## Run 101 (2026-12-04)

Google Cloud Spot VM `e2-standard-4` (4 vCPU, 16 GB RAM, no GPU), Ubuntu 24.04. Build:
`cargo build -p cmd --release --no-default-features` (CPU). The plain `cargo build -p cmd --release` turns on
CUDA by default and stopped with `CUDA Toolkit not found`. Engine commit 799ce4d1 plus the changes listed
below. Model `unsloth/Qwen3-4B-GGUF:Q4_K_M`. Every Engine ran with its own `CLUAIZ_HOME` on port 8011.
Servers on the VM: Postgres 16, MariaDB 10.11, MongoDB 8.0, and moto
(`moto_server`, an S3-compatible server) on port 9000. MinIO was planned, but its download URLs returned
HTTP 410.

### 1. Store contract on real servers

`cargo test -p cluaiz-agents --lib memory::` with `CLUAIZ_TEST_POSTGRES_URL`, `CLUAIZ_TEST_MYSQL_URL`,
`CLUAIZ_TEST_MONGODB_URL` and `CLUAIZ_TEST_S3_URL` / `_ENDPOINT` / `_KEY` / `_SECRET` set: **44 passed, 0
failed, 1 ignored**. The log prints "conformance passed" for Postgres, MySQL and MongoDB, and "s3: blobs
passed". After the outbox fix the rerun gave 46 passed (`store_contract_after_fix.out`).
The scale test (debug build, 1,000,000 events) gave: last page 9.5 ms at 1,000 events and 12.3 ms at 1,000,000;
first append after a restart 10.4 ms and 0.3 ms. The append that closed a full segment took 297 ms.

### 2. Chat with 2 agents and 1 nested agent

`e2e_chat_agents.py` (session `s_e2e_agents_101`): `agents.set` for poet and researcher, and checker under
researcher. A chat turn used the `agent_run` tool for poet, then `agents.run` for researcher and for
`researcher/agents/checker`. **24 checks, 0 failed.** The folder tree matches the README: `session.json`,
`events.jsonl`, `ledger.json` and `kv/memory.kv` in the chat folder; `agents/poet`, `agents/researcher`
and `agents/researcher/agents/checker` each have `AGENT.md`, their own events and `kv/`. Every event names
its author. The chat holds `tool_call`, `tool_result`, `agent.asked` and `agent.answered`.
`activity.day` has `model_call` and `agent_run` lines, and `activity.month` and `overview` are filled.
On 4 CPU cores, the turns with the 4B model took 392 s and 624 s.

### 3. Long chat at scale

`e2e_long.py`: 9,000 messages of about 3.7 KB went to `s_long_101` and to its agent session
`s_long_101/agents/worker` with `sessions.put_messages`, 500 messages per call.
- Both folders have `events-0001.jsonl.zst` to `events-0003.jsonl.zst` plus the open `events.jsonl`
  (5.9 MB). Each closed 8 MiB segment is about 75 KB compressed. The id and the folder stay the same.
- Writing took 2.4 s and 2.7 s for 9,000 messages; one call took 0.05 to 0.39 s.
- Opening the last 50 events took 27 ms and 17 ms; after a restart, 36 ms and 7 ms.
- After a restart, the first `sessions.put_messages` took 341 ms and 354 ms. That call reads the whole
  log, every closed segment included, to build the App's message view. The store append itself is
  flat: about 0.3 ms in test 1.
- `sessions.page` across all segments returned every event once (9,002 and 9,001, 2 pages of 5,000) in
  0.62 s and 0.42 s. The first script expected newest-first order inside a page, but a page is
  oldest-first; the corrected rerun is `t3_pages_rerun.out`.
- A retry with the same `write_id` was stored once, before and after a restart.

`ledger.json` (Pending item): a chat path with 10,000+ tool turns is not possible on this CPU VM (each
turn took minutes). So `lifecycle::ledger::tests::test_ledger_turn_cost_as_it_grows` (ignored, new)
measures the same calls the chat path makes each turn: `get`, `set_turn`, then `put`, which rewrites the
whole file. Each turn has one tool hint and one tool step. Release build:

| Turns with tool steps | ledger.json | One turn | First read after a restart |
|---|---|---|---|
| 1,000 | 0.8 MB | 3.4 ms | 1.4 ms |
| 10,000 | 7.5 MB | 41.3 ms | 11.4 ms |
| 50,000 | 37.7 MB | 230.2 ms | 70.5 ms |
| 100,000 | 75.4 MB | 473.9 ms | 137.2 ms |

The cost of a turn grows with the number of turns: the file is rewritten whole, and `get` clones the
whole ledger each turn. A debug build is about 5 times slower (2.7 s per turn at 100,000). Only turns with
a tool hint or tool steps are kept.

### 4. Users and organisations

`e2e_users.py`: **9 passed, 1 failed.**
- Five `tokens.create` calls worked. The sixth was refused with `token_limit`.
- `orgs.create`, `orgs.add_member` and `users.switch` worked.
- Sessions made in the organisation name its `org_id`, the owner and `share` `owner`, `members` or `org`.
- `orgs.delete` with `delete_after_days: 0` set `deleting_after`. After a restart, the removal job removed
  the organisation folder and its sessions, and kept the users.
- **Failed:** two API keys are not two users. `users.me` answered `u_owner` for both keys, because
  `POST /v1/cep` runs every call as the owner (`api/src/cep/http.rs`: `Principal::owner()`; decision D9 in
  its header). So "the other user sees only what share allows" cannot be tested through the API. The
  sharing rule itself (`directory::may_open`) is covered only by unit tests.

### 5. Storage modes through the Engine

`e2e_modes.py`, one fresh home per mode. The script stops and starts the database with `systemctl`.

- **Bug found:** with Postgres (`remote`) or MongoDB stopped, `sessions.put_messages` failed with
  `pool timed out` or `Server selection timeout` (`t5_before_fix_errors.out`). The outbox would have
  taken the messages, but the access check and the owner claim read the header from the remote store
  first. **Fix** (commit 6aee5cf2): the outbox keeps the last header it saw beside its queue and answers
  header reads from it while the store is down.
- **mirror:** 6 / 6 passed. The Postgres replica caught up to 5 events, writes kept working with the
  replica down, and it caught up to 10 after Postgres came back.
- **remote_cache:** 9 / 9 passed. While the database was down, the append took 0.01 s and waited in
  `outbox/pg/<session>/pending.jsonl`; it arrived after the restart. The local copy went after
  `cache_idle_seconds` (4) and came back on the next read.
- **remote** (5 / 6 passed) and **MongoDB primary** (4 / 5 passed): the event waited in the outbox and reached
  the database. The first append with the database down took 10.0 s (the driver's connect timeout);
  later calls fail fast for 15 s. The failed check expected 7 events in the database and found 12. While
  the store cannot be read, `sessions.put_messages` queues the whole list it was sent (as the comment in
  `api/src/cep/methods/sessions.rs` says), so the 5 earlier messages are stored again as new versions with
  the same `msg_id`. The App's message view keeps the newest version of each `msg_id`.
- **Records:** in all four modes, the user, organisation and activity records reached the database
  (`cluaiz_records` or the `cluaiz_records` collection).

### 6. Failure and recovery

**9 checks, 0 failed.**
- **Crash:** `kill -9` during a stream of writes (15,000 events written) left only whole lines. A cut
  line was then written by hand to stand for a crash mid-line. After a restart, `sessions.events`
  reported `skipped_lines: 1`, and the next append got seq 15,001.
- **Full disk:** the session folder was on a 3 MB tmpfs. The write failed with `No space left on
  device (os error 28)` and an error went to the caller. The 406 earlier events stayed readable. The cut
  part of the failed write was skipped and reported (`skipped_lines: 1`).
- **KV limit:** three chats saved 234 MB of KV. Then `config.set` set `kv.max_disk_gb` to 0.0001 and
  one more turn followed: every saved KV was removed and every `events.jsonl` stayed.
- **Delete:** `sessions.delete` on the chat of test 2 removed the whole folder: log, ledger, KV and
  the three agents. The agent session then reads as empty.

### Also in this run: `sessions.create` (commit dfb3394b)

`e2e_session_ids.py`: **12 checks, 0 failed.** Ids are shaped `s_<yyyymmdd>_<hhmmss>_<4>`, and two calls
give two ids. The header has owner, organisation and kind, and title, project and `kind: run` are kept.
`session.json` is written and the session is listed. Bad `share`, `kind: agent`, an organisation the caller
is not in, and a client `session_id` are refused. A chat with the created id logs into it. Found: a chat
request, `sessions.put_messages` and `agents.set` still create a folder for an id the client made.

### What this run does not prove

- That different users are kept apart through the API: every API caller is the owner.
- The ledger through 10,000 real chat turns: it was measured with the ledger calls alone.
- MinIO itself: the S3 test ran against moto.
- GPU builds, or a database on another machine (all servers were on the VM, on localhost).

Logs, raw results and scripts: [`test/cloud/runs/2026-12-04-run101-memory-e2e-vm/`](../cloud/runs/2026-12-04-run101-memory-e2e-vm/)

## Run 138 (2026-12-14): Windows storage round trip

Each of four operations copied 13 records across 12 populated kinds. Each returned empty failed and records.not_copied lists. The fixture used one organisation, two project facts, one disabled automation, one run state and an older activity line without user or organisation. It checked the primary after each switch, read the edited prompt, fact and disabled state after returning to files and reset the prompt. Counts alone cannot prove byte equality.

| Case | Evidence | Next check |
|---|---|---|
| Files to SQLite and back, copy and switch | [138](../cloud/runs/2026-12-14-run138-windows-storage/) live.log | Repeat on a clean candidate after storage changes |
| Several organisations sharing native automation files | The earlier attempt returned -32005. Its raw output was overwritten. See automation/host/src/record_copy.rs | Test ambiguous files and recovery separately |
| PostgreSQL and MySQL | [135](../cloud/runs/2026-12-13-run135-db-granite-journeys/) results/part1_live_dbs.json reports two messages and one note after restart for each | Verify all 12 populated kinds on the new code |
| MongoDB | [135](../cloud/runs/2026-12-13-run135-db-granite-journeys/) returned errors. [136](../cloud/runs/2026-12-13-run136-gaps-and-gpu/) results/mongo_live.json reports two messages and one note after restart | Check reverse copy on the new code |

Reverse copies in [134](../cloud/runs/2026-12-12-run134-engine-cloud/) (clean SQLite fixture), [135](../cloud/runs/2026-12-13-run135-db-granite-journeys/) (PostgreSQL and MySQL) and [136](../cloud/runs/2026-12-13-run136-gaps-and-gpu/) (MongoDB) omitted project_memory, automation and automation_run. This explains the nonzero count check for each kind. Run 134 also recorded -32005 in results/live_e2e_results.json. The earlier [131](../cloud/runs/2026-12-10-run131-storage-copy-records/) note probe left four kinds out, including prompt.

From the Windows repo root run cargo build -p cmd and then python -B test/cloud/runs/2026-12-14-run138-windows-storage/live.py. The script creates a temporary home on loopback port 8011. Keep 8011 free. See [Windows build details](release-and-platforms.md#run-138).

### Reproduce the organisation boundary

Use a fresh isolated home on port 8011. Start with the single-organisation fixture from Run 138. In a separate home, call orgs.create with a second organisation after users.me. Keep the personal organisation active. Create a project, save and disable an automation, then copy files to a fresh SQLite store. Capture the task result and storage.session_config before and after a separate switch attempt. Record any partial destination writes. Repeat the reverse direction from a populated database with two memberships and inspect the destination files.

The native definition path uses the project and name (automation/core/src/store.rs). The state directory uses the automation session ID built from those same inputs (automation/host/src/runs.rs). The database key also contains the organisation (automation/host/src/records.rs). Export rejects multiple memberships before using the session header to choose an owner. Restore rejects them for nonempty automation rows. A header alone cannot prove ownership of a shared file.

Report a refused transfer separately from a successful round trip. Verify the original primary remains active after a refusal. A future ownership change must also test identical names in two organisations, independent edits and deletion, restart and preservation of both sets of state.

## Run 137 (2026-12-14): four database round trips

At 8ebe2623 the CPU VM copied every populated kind both ways. Each row below is a separate database fixture with an isolated Engine home on port 8011. The reverse copy followed new writes. It should have more records.

| Store | Files to DB | DB to files | Kinds each way | Switches reported true |
|---|---:|---:|---:|---:|
| SQLite | 13 | 15 | 12 | 2 |
| PostgreSQL | 13 | 15 | 12 | 2 |
| MySQL | 13 | 15 | 12 | 2 |
| MongoDB | 13 | 15 | 12 | 2 |

All eight omission lists were empty. An additional forward retry on each store reported 13 records and no omissions. The three previously omitted kinds each had a record in both directions. Counts alone cannot establish identity or content equality. See [workspace selection](workflows.md#run-137-automation-replay) for a separate restart check.

The two-organisation fixture refused a whole-store copy with -32005. An outsider reading the other session got -32004. This covers one access check. It does not establish full isolation.

The first replica fixture omitted message IDs. The corrected fixture returned six distinct concurrent messages and no message or note errors. Both recovery calls still passed an unsupported name to storage.sync_now and got -32602. The SQL probe queried a missing sessions table. To test replay, use empty parameters for storage.sync_now and storage.sync_status, wait for the task, and verify the original IDs exactly once on the recovered replica.

In p2_fixups.json the embedding write reported changed and the retraction reported removed. Search returned an empty list. Test retrieval with a known indexed reference before counting that case as passed.

Evidence in the [Run 137 inventory](release-and-platforms.md#run-137-vm): results/p1_summary.json, the four p1 backend files, p1_multiorg.json, p1_replica_concurrency.json, p1_rep2_concurrency.json and p2_fixups.json.

## Run 139 (2026-12-14): workspace selection and replica recovery

In [Run 139](../cloud/runs/2026-12-14-run139-recheck-three-fixes/) results/cpu_recheck.json SQLite, MySQL and MongoDB each reported both switches true. After workspace selection one automation was visible in database mode and its run succeeded. Files mode showed one automation and two runs after restart. PostgreSQL workspace selection was covered separately in Run 137.

The corrected PostgreSQL recovery check found six events with six distinct IDs and two note IDs. The duplicate queries returned no rows. The expected embedding reference was retrieved before retraction. The shared automation fixture still returned -32005 with two organisations. Do not treat that refusal as a completed transfer. See scripts/cpu_recheck.py and the replica_outbox, embedding_retrieval and multiorg_copy results.
