<!-- name: automation
description: Cluaiz Automation, a layer outside the Engine: runs automations of steps that use the Engine's tools, methods and models. -->

# Cluaiz Automation (`automation/`)

Automation runs **automations**: files of steps that use the Engine's tools, methods and models. It is
a separate layer, not part of the Engine and not part of the API. The user docs are in
[docs/automation](../docs/automation/README.md).

![Automation: cluaiz serve and cluaiz automation start the host; the host runs automations defined by the core crate and reaches the Engine through events, extension routes and tools, long approvals and the WebAssembly runner](../docs/assets/engine/automation-layers.png)

| Folder | Crate | Job | Depends on |
| --- | --- | --- | --- |
| [core/](core/) | `cluaiz-automation` | The automation format and its checks, expressions, the runner, run records, automation files | Nothing of the Engine |
| [host/](host/) | `cluaiz-automation-host` | The `automations.*` methods, and the `StepHost` that reaches the Engine | `core`, `cluaiz-api`, `cluaiz-cep` |

## Rules

1. **The Engine never depends on Automation.** `cmd` installs it before `cluaiz serve` starts
   (`cluaiz_automation_host::install_with(extensions)`); the API offers one extension point for that
   (`api/src/cep/extensions.rs`).
2. **Steps reach the Engine only through its public doors.** `call` and `tool` steps go through
   `CepEngine::invoke` as the principal `automation:<name>`, so scopes, folder roots, approvals and the
   audit log are the Engine's own. `ask` steps go through the chat pipeline. There is no other way
   in.

3. **`core` has no Engine code**, so its tests run without a model or a server
   (`cargo test --release -p cluaiz-automation`).
4. **The format is described once**: `core/src/format/tables.rs`. The checker, the JSON Schema of
   `automations.schema` and the step list all read it. Operators are described once in
   `core/src/expr/mod.rs` (`OPS`).

An automation, its records and its runs are in the organisation of their project
(`cluaiz_agents::workspace::project_org`), never in the one the user has open: it runs on when the
user switches. A folder that is no project is in the machine's own user's Personal. A directory
error is returned to the run caller. The headers of an automation and of its runs save no organisation: it is
read from the project each time, so all of them follow a project that changes it.

Every `automations.*` method and every `automation.*` event asks who may open the project
(`methods/common.rs`: `store`, `seen_by`, `run_of`; `directory::role`). For others the automation, the run
and the project do not exist; a viewer of the organisation reads and starts or changes nothing. Tests:
`test_project_org.rs`.

**Whose a run is.** The automation's settings in the Engine keep who saved it last (`made_by`; never its
file, which can be copied). A run belongs to that person (`owner` in its record; the project's owner when
nobody is named) and says who started it (`made_by`; empty for a schedule, a file or a poll). Its steps act
as its owner, so `call` steps reach that person's chats and projects within the permissions of the
automation, and nobody else's. `service.rs::launch` refuses a run whose owner may no longer change the
project (`saver_has_no_access`). A saved connection of the machine is used only by the runs of the
machine's own user. A run nobody waits for is a task of its owner.

**Settings that cannot be read** (cut off or empty) stop only their own automation: `service.rs::settings_of` names
them in `system.info` (`automation_settings`), the list goes on and shows the problem `settings_unreadable`, no
trigger starts the automation, and nothing writes over them. `test_saved_things.rs` checks this, whose each saved
thing is and who made it, and a stop in the middle of a write, in files and SQLite, and in Postgres and MongoDB when
`CLUAIZ_TEST_SAVED_POSTGRES_URL` and `CLUAIZ_TEST_SAVED_MONGODB_URL` name a server.

Database restores write definitions into the matching project and JSON state into the matching automation session. Unknown projects, foreign owners and conflicting formats stop the copy.
For an offline files-to-database copy, the Automation extension exports native definitions and
saved state for registered and open projects and folders already recorded in its settings. It uses
the same project keys as live Automation, and the project's organisation in each record.
Run headers and events are sessions.

The existing `RunStore` also exposes project record list/put/delete hooks. Its
standalone folder implementation selects native files; `SessionRuns` forwards
`automation` and `automation_run` through the Engine's existing record primary,
replicas and outbox. Project ids reuse workspace scope resolution, and reads
return only rows of the project's organisation. A key begins with the project id alone: an id is
given once, so two organisations never share one.
This hook does not create another Backend or queue. Native-file owners remain
responsible for their file writes.

Native copies share one location per project and automation name. The project alone says which
organisation a record is in, at export and at restore: a row that names another one is refused
(`a_copy_refuses_an_automation_of_another_organisation`). Restore checks the keys, owners and
state JSON for one record kind before writing any file of that kind. A later
filesystem error can still leave earlier writes in place. Correct the error
and repeat the copy. Run `cargo test -p cluaiz-automation-host` to check that
a foreign second row leaves the first definition and settings unchanged.

Automation definitions and settings now read that primary before their native
copies. File saves, format replacement, delete and settings changes hold one
process-local operation lock. Definitions retain their JSON/YAML text, including
comments; a database-backed file has no invented modification timestamp. CEP and
direct tool calls return storage errors; trigger listeners report storage errors.
The existing tool-list extension returns a list only, so an unavailable source
is logged and omitted from that list.
Save holds the guard across overwrite/permission checks and both definition and
settings writes. Enable/disable hold it across the whole settings read/modify/write;
delete holds it through removal and state forget. Internal helpers do not lock again,
and async trigger restarts happen after the guard is released.

Run 125: the host suite passed 3 tests; core suites passed 73, 1, 6, 20 and 20;
live CEP on isolated port 8011 passed 7 checks with files and SQLite primaries. These counts overlap. Setup, limits and rerun commands are recorded in
[memory and storage](../test/benchmarks/memory-and-storage.md#run-125-2026-12-09-automation-definitions-and-run-state).

Settings and saved state share validated state-file keys and atomic native
replacement. They read the configured record primary before native files; corrupt
JSON and I/O errors are returned. State forget deletes record replicas too when
files are primary. Core unit tests passed 73 (run 125).

Previous values and idempotency outputs use those state helpers under the
complete-operation lock. Failed reads stop main-step execution through normal
run finalization; task replies and saved records retain secret masking. Successful
work followed by a failed state write returns a failure, with the work already
performed. The 20-test power suite checks the failure and masking path (run 125).

Trigger counters, schedule cursors, poll baselines and dedupe keys use the same
primary and lock. Clock state failures remain visible and retry after 30 seconds;
poll baseline and clearing its old error share one write. A run already launched
is still reported as started if its later counter write fails; the error is logged
so a client does not retry an already started run. Cross-home trigger state is
covered by the 3-test host suite; the live clock recovery check is in run 125.

Journal reads, run discovery, reopen and retention return storage errors through
their existing callers. A missing folder can be empty, but corrupt run JSON and
unreadable events fail rather than becoming an empty journal. Existing resume
assertions retain their checks and unwrap the new storage Result. The full core
suites passed 73 + 1 + 6 + 20 + 20 (run 125).

Run headers and events keep their existing session EventStore representation.
Discovery lists configured primaries and filters org and current routing, instead
of enumerating local folders. Run routes use the resolved project ID even when
an existing parent header omits it. Registered database projects also participate
in trigger discovery. Two homes with a project primary different from the default
passed run read/update/event read/delete in the host suite (3 passed, run 125).

Registered projects use their stable project ID for automation state, run session
identity, concurrency and listener keys. Public project values remain folder
paths. Store captures the ID once; native operations resolve the current physical
folder under the existing project lock. Shared state I/O normalizes path and ID
callers at the same boundary. The lock is released before asynchronous work.
An unregistered workspace keeps its path identity.

Run session headers already carry project_id. The internal RunRecord identity is
restored from that header and preserved through secret masking without adding a
public result field. A renamed record rebases its project and module folder
together. Unlink leaves completed run history discoverable. Event self-checks use
the saved run identity instead of resolving a vanished launch path.

Run 125 A0: host tests passed 3/3 in 4.33 seconds, including a Store retained over
rename, module-folder rebasing and history after unlink. A live default-workspace
run and files/SQLite rename cases passed. Each rename case waits during a real
run and checks eight conditions: completion, enabled definition, previous values,
current-project history, self-event suppression, a second automation's event
runs, and absence of the old folder before and after completion. Final combined live suite passed10 cases; final build
passed in 1m57s. Release core passed73+1+6+20+20, host3/3 (7.36s);
full release memory passed86,0 failed,1 existing ignored (4.85s). Exact commands and limits remain in the benchmark record.

## `core/src`

| File | Job |
| --- | --- |
| `format/tables.rs` | Every field of the file, every step kind and trigger |
| `format/parse.rs` | JSON or YAML 1.2 text to one JSON model |
| `format/check.rs` | Structure: unknown and missing fields, types, kinds, expressions, cron, timezones |
| `format/json_schema.rs` | The JSON Schema made from the tables, and a short one for the argument of a function a model calls |
| `format/mod.rs` | A step's kind, generated ids, inner step lists, walking every step |
| `validate/mod.rs` | Meaning checks in order, with the problems they report |
| `validate/graph.rs` | Ids, `needs` and references: which step can read which, cycles, a step read before it can have run |
| `validate/uses.rs` | What each step uses: tools and methods that must exist (`parse_tool`), the permissions the automation needs, and warnings (outside content reaching tools: `untrusted_with_tools`) |
| `validate/tests.rs` | Validation tests |
| `problem.rs` | A problem of `automations.validate`: `code`, `path`, `message`, `severity` (error / warning), an optional `fix` and line / column |
| `error.rs` | The error of a failed step or run: `{ kind, message, step, details }`; 19 kinds; which are retried by default, and `cancelled`, `permission`, `approval_rejected`, which are never retried |
| `expr/mod.rs` | Expressions: JSON objects with one operator. The operator table (`OPS`, read by the evaluator, validation and `automations.schema`) and the evaluator; limits: depth 64, 1,000,000 operations, 100,000 list items, 10 MiB of text, 1,000-character patterns. They only compute: no tools, files, network or endless loops |
| `expr/values.rs` | Rules every operator shares: equality, ordering, numbers, types, times |
| `expr/ops_data.rs` | Logic (`not`), comparison, types and conversion, numbers, encoding |
| `expr/ops_text.rs` | Text operators; `null` text is `""`; patterns run in linear time (no look-around or back-references) |
| `expr/ops_list.rs` | List and object operators on plain values (`some`, `every`, `filter`, `map`, `find_item`, `count` are in the evaluator, since they work out a condition per item) |
| `expr/ops_time.rs` | Time operators on RFC 3339 text; day of week and time of day in the automation's timezone |
| `expr/tests.rs` | Expression tests |
| `refs.rs` | Paths and `${{ }}` references |
| `schema.rs` | The part of JSON Schema used for inputs, `output_schema` and tool inputs |
| `permissions.rs` | Permission patterns, read the same at save and at every step |
| `limits.rs`, `units.rs` | Run limits, step timeouts, durations and sizes |
| `run/context.rs` | What references and expressions read: inputs, trigger, run, previous values, steps; steps are kept per list, so a step inside a branch or a loop item is seen only there |
| `run/mod.rs` | One run: the state its branches share, the run clock (waiting is not running), finish, `rerun` |
| `run/step.rs` | One step (when, approvals, retry, timeout, on_error, output), and a list's steps by `needs` |
| `run/kinds.rs` | `tool`, `call`, `ask`, `if`, `switch`, `each`, `set`, `return`, `fail` |
| `run/branching.rs` | `parallel`, `repeat`, and branches that run together (`each` with `parallel` too) |
| `run/waiting.rs` | `wait`, `approve`, and questions to the owner, with deadlines that survive a restart |
| `run/reaching.rs` | `emit`, `run`, `code` |
| `run/agent.rs` | `agent`: rounds of tool calls run as the automation, and the outside-content rule |
| `journal.rs` | Run records and events behind the `RunStore` trait (the host keeps them as sessions; `FolderRuns` for tests) |
| `run/state.rs` | Values kept between runs: `changed`/`previous`, idempotency keys |
| `store.rs` | Automation files in the project and user folders, and the owner's decisions |
| `trigger/mod.rs` | An automation's triggers, and the checks every event passes: `filter`, `dedupe`, `inputs` |
| `trigger/cron.rs`, `trigger/timing.rs` | Cron lines in a timezone (daylight saving too), `every`, missed times and `catch_up` |
| `trigger/poll.rs` | One poll as the automation, and whether its answer is new |
| `trigger/files.rs` | Which files count, and when a touched file settles into an event |
| `trigger/webhook.rs` | Secrets and HMAC signatures, and a request as `trigger` |
| `trigger/tests.rs`, `format/check/tests.rs` | Trigger and structure-check tests |
| `trigger/state.rs` | What triggers keep: last planned times, counters, errors, poll answers, `dedupe` values |
| `host.rs` | `StepHost` and `Catalog`: what a run asks of the Engine |
| `ease/mod.rs` | The palette of `automations.nodes`: step kinds, triggers, operators, from the format's tables |
| `ease/explain.rs` | An automation in plain words, with no model: triggers (cron lines too), steps, conditions, what it touches |
| `ease/draft.rs` | What `automations.draft` and `automations.fix` give a model and read back (`automations.nodes` gives the same text with `guide: true`, for a model that writes the file itself): the format in short, the nodes, corrections, changes as JSON Pointers, sample data for a test |

## `host/src`

| File | Job |
| --- | --- |
| `lib.rs` | `install()`: the extension the API serves |
| `record_copy.rs` | Exports the native files Automation owns for a storage copy; run logs and headers are copied as sessions |
| `service.rs` | Runs as CEP tasks, `concurrency`, runs that go on after a restart |
| `engine.rs` | The `StepHost`: CEP calls as the automation's principal, `ask` through the chat pipeline, questions to the owner as approvals |
| `folders.rs` | Where the folders of `permissions` lead: the place kept at the user's yes, the comparison before and during a run, the words the user reads |
| `ingest.rs` | `call: ingest`: the Engine's ingest route for a step, inside the automation's folders, network hosts and models |
| `routes.rs` | `call: embeddings`, `speech` and `transcription`: the Engine's own route handlers for a step, with the automation's models, and sources read as `attachments` reads them |
| `chats.rs` | The chat a model step names in `session`: an existing one as it is, or one made for the automation (`state/chats.json`); the run's user; tool rounds as tool steps of the chat |
| `attachments.rs` | `attachments` of `ask`/`agent` as the App's content parts (data URIs), read only where the automation may read; `project_root` for relative paths |
| `catalog.rs` | What is installed and callable, read through `tools.list`, `models.list` and the method registry; the nodes of `automations.nodes` |
| `methods/` | `automations.schema`, `validate`, `save`, `get`, `list`, `delete`, `enable`, `disable`, `run`, `rerun_from`, `runs`, `run_get`, `nodes`, `explain`, `draft`, `fix` |
| `methods/common.rs` | What the methods share: scopes (project / user), reading an automation from params, summaries, typed errors, the owner's confirmation of permissions |
| `methods/switch.rs` | `automations.enable` / `automations.disable`: an automation's triggers on or off; a disabled automation can still be run by hand |
| `methods/drafting.rs` | `automations.draft` / `automations.fix` as CEP tasks: a model writes or corrects an automation (`Talk` keeps the conversation, with an answer schema when the model takes one), Automation checks it and gives the problems back, up to `rounds` correction rounds (default 3, at most 5); nothing is saved |
| `tools.rs` | The `tool` trigger: automations listed as `automation.<name>` for MCP clients, chats and the coding agent, and a call that runs one |
| `triggers/` | What listens for enabled automations: clocks, polls, folders (`notify`), Engine events; `fire` starts every triggered run |
| `triggers/clock.rs` | `schedule` and `every`: wait for the next planned time, start a run, run missed times as `catch_up` says (Automation off, automation disabled, computer asleep) |
| `triggers/poller.rs` | `poll`: every N minutes run the tool or method as the automation; a run starts when the answer has something new; a failing poll is recorded and tried next time |
| `triggers/watcher.rs` | `file`: the system tells which paths were touched; a file still for `debounce` becomes `created`, `changed` or `removed`; files already there are not new |
| `webhook.rs` | `POST /v1/hooks/<automation>[/<trigger>]`, served without the API token, proved by the automation's secret |
| `reach.rs` | Events for `emit` and `wait`, run addresses (`/v1/hooks/runs/...`), other automations, WebAssembly modules |

## What is built

Built: the format and every check, all operators, all seventeen step kinds, the common step fields
(`when`, `needs`, `retry`, `timeout`, `on_error`, `approve_before`, `idempotency_key`,
`on_unknown`, `secret_output`, `output`), steps that run together (`needs`, `parallel`, `each`
with `parallel`, within `limits.max_parallel`), run records with resuming after a restart (waits
keep their deadline), secrets masked in records, every trigger (`manual`, `schedule`, `every`,
`webhook`, `poll`, `file`, `engine`, `event`, `tool` for MCP clients, chats and the coding agent, `startup`) with `filter`,
`dedupe`, `inputs`, `catch_up` and `jitter`, the sixteen methods above (drafting, explaining and
fixing automations among them), and `cluaiz automation`.

The Engine side has small, additive pieces for this: Engine events (`cep/src/events.rs`), extension
routes (`Extension::routes` in `api/src/cep/extensions.rs`, outside the API token check), extension
tools (`Extension::tools` and `call_tool`, listed by `api/src/cep/mcp.rs` and offered in chats by
`api/src/handlers/chat/automations.rs` with the `chat.automation_hint` prompt; the terminal agent reads them in
`cmd/src/agent/automations.rs`), an
approval open for longer than the usual five minutes (`ApprovalStore::request_for`), and a module's
own function, fuel and hosts in the WebAssembly runner (`wasm::run_module`, `NetAccess::for_hosts`).

Model steps go through the Engine's own chat (`chat_completions`, `host/src/engine.rs` `ask`), with
the chats, files and tools the App's chat uses:

- `session` on `ask` and `agent` (`host/src/chats.rs`): an existing chat is used as it is (its header
  is never changed) when it is a plain chat (kind `chat`) of the automation's project, or of a
  project in `permissions.projects` (`permissions::chat_allowed`); any other name makes a chat with an Engine id, kind `chat`, `parent` the
  automation's session, the run's project, `app: { source: "automation", automation }`, and keeps
  `name -> id` in the automation's `state/chats.json`. `sessions.list` with `parent` lists them.
- `attachments` on `ask` and `agent` (`host/src/attachments.rs`): the content parts the App sends
  (`image_url`, `audio_url`, `video_url`, `file_url`), read only inside the automation's folders,
  hosts and run files, once per step; a relative path starts at the project's folder.
- `tools` on `ask` (up to 3 rounds) and `tool_search` on `agent` (the chat's `tools.discover`, then
  `permissions.tools`), with every call in `detail.rounds`. A dry run calls only read-only tools in
  these rounds. In a chat only the step's first request goes through the chat; when the step asked
  again (tool rounds, schema retries), `StepHost::end_chat` logs the final answer with the chat's
  `ingest_turn` at the first answer's place, each call as a tool step. A step that failed with no
  answer takes back the empty first answer and its own message: one exchange per step, or none.
- `settings` on `tool`: values for that call only (`tool_env::for_call`, `tools.call` `settings`);
  `env:NAME` reads a secret named in the automation's `secrets` from the Engine's environment, also
  when the text comes from an expression; the one-off MCP server of such a call is stopped
  however the call ends.
- `call` to the Engine routes `embeddings`, `speech` and `transcription` (`host/src/routes.rs`), each
  through the route's own handler, as `ingest` is.

Triggers listen for the automations of every project
an automation was saved in (the `project` of each automation's settings, `runs::projects`) and of
the current workspace. The methods work on the project named by `project` (a project id from
`projects.list`, `methods::common::store`), else on the current project. A chat in a project is offered
that project's `tool` automations (`tools.rs` `offered`, from `ToolsEngine::current_project`); MCP clients
and chats outside a project are offered the current folder's (a chat only if its user may open that folder). A
folder that is no project, such as the default workspace, is the machine's own user's: for everybody else a method
without `project` finds nothing there (`methods::common::folder_role`). When no project is chosen, the default workspace (`<Cluaiz home>/workspace`) holds
the automations (`Service::store`). A linked project's files are in its workspace folder
(`ProjectFolder::agents`, `Store::agents`), never in the user's folder.

## Tested

Model steps in the Engine's chat, live on an isolated server (2026-12-22, Windows 11, debug build, port
8011, `CLUAIZ_HOME` a new test folder), with a local OpenAI-compatible test provider (`stub`, port 8012)
that records every request, and a local test MCP server (`echo-live`, one tool, one setting):
- a project automation with `session: daily-notes` made the chat `s_..._3q7b` (kind `chat`, `parent`
  `auto_deed095f_chat-live`, `project_id` the project, `app.source` `automation`), listed by
  `sessions.list` with `parent` and with `project_id`;
- the second run's request held run 1's message and answer, and run 3's held both;
- an existing chat used as it is: only `last_seq` and `updated` changed in its header;
- a PNG and a PDF: the model got `image_url` with a data URI and the PDF's text from the chat's own
  extraction, with and without a chat, and a path outside `permissions.folders` was refused (`permission`);
- `ask` with `tools`: one round, the call and its result in `detail.rounds`, and in a chat the
  `tool_call`/`tool_result` events and the final answer;
- `agent` with `tool_search`, `session` and two attachments: `tools.discover` found
  `mcp:echo-live/echo`, the agent called it, and a second run in the same chat sent a history with
  no `tool` message;
- a `tool` step with `settings: { LIVE_REGION: env:CLUAIZ_HOME }`: the tool saw the value, the record
  shows `***`, and the next call without settings did not see it; `tools.call` with a setting the
  tool does not declare was refused (`-32602`);
- `call` to `embeddings`, `speech` and `transcription` reached the test provider through the routes'
  own handlers (two vectors, a WAV data URI, a transcript of the 32 437-byte upload), and a path
  outside the folders was refused.

`cargo test -p cluaiz-automation`: 80 + 1 + 7 + 10 + 2 + 20 + 3 + 24 passed. `cargo build -p cmd` passed.

Automations in projects, runs as sessions, live on an isolated server (2026-12-03, Windows 11, debug
build, port 8011, `e2e_automations.py`): saved into `<project>/.agents/automations/hello.yaml`, no
`~/.cluaiz/flows` made, `flows.list` answers "method not found", a run succeeded with its output and
is the session `auto_<key>_hello/runs/<run_id>` (`session.json`, `events.jsonl`, `files/`, kind `run`,
parent the automation's session), its events read with `sessions.events`; a run in a 60 s `wait`
went on after the server was stopped and started again (`attempt` 1, succeeded); `automations.delete`
removed its one finished run; a `startup` automation saved in a second project fired after the
restart while the first project was current. 17 checks, 0 failed. `cargo test -p cluaiz-automation`: 71 + 1 + 6 +
19 + 20 passed.

`cargo test -p cluaiz-automation` (crate `automation/core`) on 2026-11-22 (Windows 11): unit 71 passed
(with `a_step_that_has_not_finished_keeps_its_id_and_kind`: `automations.run_get` gives a running step its id
and kind, which the App's canvas needs to show it); integration 1, 6, 19 and 20 passed. `automation/host` depends on `cluaiz-api` and was not run (native
backend build).

Automation tools with the lazy snapshot, live on an isolated server (2026-11-21, Windows 11, debug build): with no
automation saved, the chat preflight's "skills + tools" part went from 15-17 ms to 1-2 ms over 8 requests; a saved
automation with a `tool` trigger was still listed by MCP `tools/list` as `automation.weekly-report` and offered in a
chat ("Please write the weekly report"), which called it.

Chat tool offer per project, live on an isolated server (2026-12-18, Windows 11, debug build, Qwen3 1.7B
IQ4_XS): an automation with a `tool` trigger saved in a linked project was offered to a chat in that project
and not to a chat outside it; one saved with no project was offered only outside; the project chat's call
started a run of that project. 6/6 checks; script `.agent/tool-offer-1218/offer.py` (git-ignored), run with
`CLUAIZ_HOME=<test home> CLUAIZ_PORT=8011 cluaiz serve -v > server.log` in the same folder.

Document text in a step (`call: ingest`), live on an isolated server (2026-12-21, Windows 11, debug build, port
8011): a file inside the granted folder read, one outside it refused, `~` paths, a host in and out of
`permissions.network`, a redirect to a host that is not granted refused, a local address behind a `*.` pattern refused, a
network share outside the folders refused, a missing document, a model that is not granted refused, a dry run, a
file reference of the run read and one made outside opening nothing. 32 checks, 0 failed. A whole folder indexed and searched by meaning with steps only (`fs.list`,
`ingest`, `embeddings.put_document`, `embeddings.search`): 6 checks with an embedding model (first run 5.5 s, second
3.2 s on the index already made) and 1 without one (a clear error). Scripts `.agent/ingest-step-live.cjs` and
`.agent/folder-search-preset-live.cjs` (git-ignored), run with `EMBED_DIR=<embedding model folder> node <script>`.
`cargo test -p cluaiz-automation -p cluaiz-automation-host`: 77 + 1 + 6 + 20 + 24 and 6 passed. Two timing tests in
`core/tests/power.rs` (`a_wait_goes_on_after_a_restart...`, `waiting_does_not_count...`) failed in some runs while the
machine was busy with a build, and passed in the others.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| Automation is its own layer, outside the Engine and the API | automations use the Engine through small additive hooks (events, extension routes and tools) and can change without touching Engine code | automations inside `api` |
| A step kind the runner does not know fails with `invalid_input` ("is not a step kind"); every field in the format runs | an automation must never look like it ran a step that does not exist; the earlier "not built yet" errors were removed once each field worked | keep a "not built" error kind for fields still in the format |
| Model steps use the Engine's chat (`chat_completions`) with the same sessions, attachments and tools as the App's chat | one chat, one memory and one set of permissions checks; an automation's chat opens in the App like any other | a separate model call path for automations |
| An automation's chat gets a flat Engine id (`s_<date>_<time>_<4>`), with `parent` the automation's session, not a nested id under `auto_<key>_<name>/agents/` | a session id with `/agents/` is an agent's session: the chat answers as that agent (`ingest_events.rs` `agent_of`), the agent depth limit counts it (`agent_tool.rs`) and organisation clean-up skips it (`orgs.rs`); `sessions.list` finds the chat by `parent` | nest it under `agents/` |
| Only a step's first request goes through its chat; when it asked again, `end_chat` logs the final answer with `ingest_turn` at the first answer's place; a failed step with no answer takes back its message and the empty answer | the chat logs an answer only after a user's message (`context_plan.rs` turn key), so an answer after tool results was lost; `tool` messages without their calls, and empty answers, in a chat's history are refused by providers on the next run; a retry that edited the step's message was logged as `message.edited`; a message left without its answer puts two user messages in a row, which strict chat templates refuse | log every round as chat messages |
| `session` names only a plain chat of the automation's own project (or of `permissions.projects`) | a session id can come from an input or a webhook body; without the check a step could write into another automation's run, an agent's session or another project's chat | any session the owner may write |
| Relative paths of `attachments`, `ingest`, `embeddings` and `transcription` start at the project's folder (`attachments::project_root`) | `call` steps already resolve paths there; the Engine's current workspace (used before) is the default workspace for a project automation, so `./files` named a folder that did not exist | the Engine's current workspace |
| Methods take `project`, a project id | the Engine's current workspace is one value for every client, and opening a project in the App does not change it, so the App's automations all went to the default workspace (seen 2026-12-18: `ab.yaml` and `new-flow.yaml` in `~/.cluaiz/workspace/.agents/automations/` while projects were open) | every client sets `workspace.set` before each call (two clients overwrite each other) |
| A linked project's automation files are in its workspace folder (`<Cluaiz home>/workspace/<id>/.agents/automations/`) | a linked project keeps Cluaiz files out of the user's folder, as its `project.json` already is; before, `ProjectOperation::root` (the user's folder) was used and the files went there | write `.agents` into the user's folder |
| `call: ingest` runs the ingest route's own handler | one owner for text extraction; the step adds only the automation's limits | a second extractor in `automation`, or an HTTP call to the own server (needs the owner's token) |
| A URL given to `ingest` is downloaded here: each redirect (5 at most) is checked against `permissions.network`, and a host only a pattern matches must have a public address (`http_fetch`'s own check, `net::is_public`) | the route follows a redirect to any host, so a granted host could have sent a step to one that is not granted, or to this machine | hand the URL to the route and check only its first host |
| A file reference (`$file`) names only a file in a run's `files` folder (`run/context.rs` `file_path`), and a run's steps may read their own (`RunInfo.files`) | a webhook body can hold `{ "$file": ... }` too, and `${{ trigger.body.x.y }}` opened that path; and a large output given to `fs.read` or `ingest` was refused, being outside the granted folders | trust every object with `$file` |
| A mocked `set` step puts its values into `vars` | the App's pinned outputs are mocks, and later steps read `vars` | only its output |
| `tools.rs` reads the catalog snapshot (every method and tool) only when some enabled automation has an enabled `tool` trigger | chats ask for the automation tools on every message; reading the snapshot each time cost 15-17 ms per request on a desktop (debug build) and about 60 ms on a 1 vCPU VPS (measured 2026-11-20); with no such automation it is now 1-2 ms | cache the snapshot (it must follow tool and method changes) |

Linked project test: `cargo test -p cluaiz-automation-host` (2026-12-18, Windows 11): 5 passed, with
`runs::linked_tests::linked_project_automations_stay_out_of_the_user_folder` (a linked project's
automation saved, found by folder and by id, run folder kept, removed; the user's folder gets no
`.agents`). `cargo test -p cluaiz-automation`: 73 + 1 + 6 + 20 + 20 passed.

### Step identity during replay

The session store reserves top-level id and kind for each event. The host writes step_id
and step_kind on step_started and step_finished and restores the journal names when reading.
Nested inputs and outputs keep their own field names. This lets rerun_from locate the start
of a step and count completed steps before it. A discarded ID cannot be inferred safely.

Run 137 at 8ebe2623 logged both names being dropped and returned step_not_found for s1.
Run cargo test -p cluaiz-automation-host to check the replay positions in files and SQL.
Then start a fresh two-step run, rename its project during the wait and rerun from s1.


## Confirmed folders

`permissions.folders` is confirmed as text, and a link can send the same text elsewhere later. So the place
each folder leads to is kept in the automation's settings, inside the confirmed permissions
(`folders_resolved`), and compared before a run starts and again at each step (`folders.rs`).

| Decision | Why | Alternative not taken |
|---|---|---|
| The place is kept at the yes and compared | Path and place are what the user agreed to | Refuse every link: a user whose folder is a link could not use it |
| Only the user's yes writes a place (`common::confirm`: save, enable, an unsaved run) | A run, a draft, or a save that needs no new yes would accept a link that appeared in between | Write the place at the first run |
| A link is confirmed only with its place in view: `folders_lead_to` comes back with the yes, or the approval names it | A yes to the path alone says nothing about the place | A warning beside the yes |
| A path that does not exist yet is granted as a write resolves it | A step may create a file or folder; the place is the path itself | Grant only what exists: the step failed with "needs roots" |
| No kept place means not confirmed | Filling it in silently would accept a link that is already there | Fill it at the start of the Engine |
| Paths are compared resolved; Windows and macOS in any letter case | Short names, `\\?\`, `/` and a mapped drive are the same folder | Compare the text |
| Paths relative to the project follow it when the Engine renames its folder | Only the last name may differ, and the project's folder may not be a link | Ask after each rename |

What it protects from: a link or junction that is put in place of a confirmed folder or file, or pointed
elsewhere, by another automation, a synced folder, an unpacked archive or a program that can write there.
What it does not protect from:

- A program with the user's own rights, such as the shell of a chat with full access where commands are not
  confined. It can write the other place itself, or the settings that hold the yes.
- The short moment between the check and the write. `fs.write` resolves the path, checks it and opens it by
  name. Refusing a link at the last name only would leave the folders above it open; closing it fully needs
  every `fs.*` method to work from an open folder handle, with other calls on each system.

Tests: `cargo test -p cluaiz-automation-host test_new_paths -- --nocapture` (its own home, no model) saves, runs
and writes through the real methods. On 2026-12-23 (Linux) all its cases passed. Before the change a new file
and a new folder were refused, and the file behind a link was overwritten. The spellings of Windows
(`spellings`) run only there.

## Personal runs list

`automations.runs` without `project` lists every project's runs. `personal: true` lists only the runs
of the personal automations: those in the current folder, which `automations.list` gives without
`project` (`methods/runs.rs`, `select_runs`). It is refused together with `project`. The filter
compares the run's project folder with the current folder's, as the `project` filter does.
Test: `cargo test -p cluaiz-automation-host --lib test_personal_runs` (a run in the current folder and
one in a created project, under an isolated `CLUAIZ_HOME`); before the parameter existed the request
was refused (`unknown field personal`).

## Cross-project nested runs

A run step can name a registered `project` id. Source `permissions.projects`
and destination `permissions.run_from` are exact id lists, with no wildcard.
`host/src/cross_project.rs` checks both saved grants and the caller's grant;
child steps repeat the check after waiting, resuming and before retries.
Both projects must be in the same organisation. Child permissions and
credentials are not inherited. Protected HTTP steps use `host/src/http.rs`: the run needs the confirmed HTTP tool and exec scope, uploads also need the folder grant, and each exact request waits for a one-use owner approval. Personal project scope and current grants are checked again after the wait. The format table also drives schema, nodes and
explain; step input records include the destination.

Checks to run on the authorized VM: `cargo test -p cluaiz-automation --test
project_runs` and `cargo test -p cluaiz-automation-host --lib cross_project::`.
These checks have not run in the local continuation.

## Pending

| Item | Seen | Next step |
|---|---|---|
| Automation templates as a registry kind, registry suggestions in `automations.draft`'s `missing`, `step.output_delta` streaming (`stream` is accepted and logged), multipart and binary webhook bodies, WebAssembly components (WIT) | not in the code (2026-12-22) | build each when it is planned |
| A step's attachments are sent to the model but not kept in the chat; the chat shows the step's text | live, 2026-12-22 | keep them as the App's attachments are kept, when the App's form is fixed |
| While a step's tool rounds run, its chat shows an empty answer; the final answer replaces it, and a failed step takes it back with its message | live, 2026-12-22 | show the rounds as they happen, if the App wants it |
| `cargo test -p cluaiz-automation-host` (with the new `attachments` unit test) was not run in the change of 2026-12-22 | it builds `cluaiz-api` tests (native backend build) | run it on a machine with room for that build |
| The cases of confirmed folders on Windows (junctions, `\\?\`, short names, a mapped drive, letter case) | tested on Linux only (2026-12-23) | `cargo test -p cluaiz-automation-host test_new_paths -- --nocapture` on Windows |
| Restart followed by executing an actual code module after project rename | Source rebasing and retained-Store tests cover its paths; no live module execution | Run a module fixture through restart |
| The coding agent (`cluaiz agent`) and MCP clients are offered the current folder's `tool` automations, not those of the project the agent works in | `cmd/src/agent/automations.rs` lists MCP `tools/list`, which has no project (2026-12-18) | send the agent's project with the list and the run |
| Linked projects saved with 0.3.0 have their automation files in the user's folder; they are no longer listed | the store reads only the workspace folder now (2026-12-18); none on the test machine | a one-off move script, if any user has such files |
| Cross-store partial writes | Primary or step side effects can precede a later error | Keep errors visible; no cross-store transaction claim |
| A chat that calls an automation whose `ask` step loads the chat model with other settings gets "Model/configuration changed before execution; retry" on its next step | live, 2026-11-21: "Please write the weekly report" with an automation `weekly-report` (one `ask` step) | the automation's `ask` should run with the chat's loaded settings, or the chat should reload instead of failing |
