<!-- name: cep
description: The CEP protocol core (crate cluaiz-cep): JSON-RPC 2.0 envelope, method registry and dispatcher, reachable over HTTP, MCP and native calls. -->

# CEP protocol core (`cep/`, crate `cluaiz-cep`)

CEP, the Cluaiz Engine Protocol, carries every Engine-specific operation as a JSON-RPC 2.0 method. The same methods are reachable three ways:

- `POST /v1/cep`
- the C functions `cep_call` / `cep_free`
- `/mcp`

This crate is only the protocol. It knows nothing about HTTP, models or the Engine's state, so its tests run without the CUDA build:

```bash
cargo test --release -p cluaiz-cep
```

Reference for every method (parameters, errors, examples): [`docs/api/cep/`](../docs/api/cep/README.md);
the same list as OpenRPC: [`docs/api/cep/openrpc.json`](../docs/api/cep/openrpc.json).

![A CEP call: transport, JSON-RPC envelope, registry and schema check, principal scope, method, approval or task, and an audit line for every non-read call and denial](../docs/assets/api/cep-call.png)

| File | Owns |
|---|---|
| `envelope.rs` | JSON-RPC 2.0 parsing and responses: by-name params only, the `params._meta` split, batch and depth limits |
| `error.rs` | `CepError`, the standard codes, server codes -32001..-32010 with a stable `data.type` |
| `registry.rs` | `Registry<Ctx>`, `Meta`, `Call`. A method's params type is its schema (schemars). Bad names, duplicates and missing examples panic at start. `Meta::stream_packet` keeps the accepted packets of a stream (microphone audio) out of the audit log, so they do not push out the calls that matter; their refusals, the packets that call `Call::audit` (the one that starts a turn) and every other method are audited as before (`a_packet_that_starts_work_is_audited_when_its_method_says_so`, `accepted_stream_packets_are_not_audited_and_everything_else_is`). |
| `principal.rs` | `Principal`, `Scope` (read / write / exec / admin), roots, the owner, and `groups`: the CEP method groups (the part of a method name before the dot) a principal may call, `None` for all. An API key's `groups` setting fills it; `dispatch.rs` refuses a method outside them with `forbidden`, and `discover.rs` leaves it out of `rpc.discover` |
| `approval.rs` | Approvals bound to principal + method + params hash, used once, with expiry; waiters for the chat agent loop. An answer given before its caller waits is kept for it (`test_an_answer_before_the_wait_is_not_lost`). `target` gives what the user was asked, for a method that must see that its approval named the same thing |
| `task.rs` | Tasks for long work: working / completed / failed / cancelled, progress, an events cursor, per-principal limit. `start_scoped` binds a task to one organisation, project and chat (`TaskScope`): `tasks.*` and the event ring never show it, `scoped_status` / `scoped_result` / `scoped_cancel` need the same scope, and `stop_confirmed` tells when the worker really returned. A failed one shows the `reason` its worker named (`TaskHandle::reason`, a constant) or `deadline`, never the error's text; `running` counts the jobs of a method for all principals until their workers returned. Work that panics or is aborted ends its task as failed and gives its place back (`Finish`, a drop guard; before, such a task stayed `working` until it expired) (tests: `test_scoped_tasks.rs`) |
| `discover.rs` | The OpenRPC document, filtered to what the caller may call |
| `protocol.rs` | The crate's own methods: `rpc.discover`, `tasks.get` / `result` / `cancel` / `list` |
| `dispatch.rs` | `Engine::call` (bytes in, bytes out) and `Engine::invoke` (one call, used by MCP). A panic in a method becomes `-32603`. A method runs to its end when its caller leaves, unless the call sets `stop_with_caller`. A caller inside the Engine that asks the user itself sets `asks_itself`: the `approval_required` error then says what is asked, and no approval is opened. |

Adding an Engine method (from `api/src/cep/methods/<group>.rs`):

```rust
registry.add(
    "notes.pin",
    Meta::new(Scope::Write, "Pins or unpins a note").example(json!({"id": "n7", "pinned": true}), json!({"id": "n7", "pinned": true})),
    |ctx: CallCtx, call: Call, p: PinParams| async move { /* domain call */ },
);
```

Rules for every method:

- The params struct has `#[serde(deny_unknown_fields)]`.
- The method has one scope and a real example.
- If it is not built yet, it returns `CepError::not_implemented`, never a fake success.

## Engine events

[`src/events.rs`](src/events.rs): short notices that something happened (a task ended, an approval was asked or answered, a model was downloaded, a model load moved a step, a tool was installed). `publish(name, data)` sends one. Events carry ids and names, never content (no chat text, no file data). Two ways to read them:

- `subscribe()`: a live receiver inside the process (Automation starts flows on it). With nobody subscribed, no live notice is sent.
- `read_since(after, limit)` / `wait_since(after, limit, wait_ms)`: every notice also goes into a ring of the newest `RING_CAPACITY` (1024) with a sequence number `seq` (from 1 for each Engine run). CEP `system.events` (`api/src/cep/methods/system.rs`) reads it by cursor and long-polls up to `MAX_WAIT_MS` (30000 ms), so a client outside the process sees loads it did not start. Reference: [`system.events`](../docs/api/cep/system/system/system.events.md).
- `note(name, data)`: a notice only for the ring. `system.events` knows its caller and leaves out what the caller may not see; a live subscriber gets every notice unchecked, so it does not get this one (used by `artifact.*`).

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| The protocol crate knows nothing about HTTP, models or Engine state | one method set serves HTTP, the C ABI and MCP; the crate's tests need no CUDA build | protocol code inside `api` |
| A method's params type is its schema (schemars), with `deny_unknown_fields` | the schema in `rpc.discover` cannot drift from the code, and a misspelled field is an error, not ignored | hand-written schemas |
| Approvals bound to principal + method + params hash, used once, with expiry | an approval for one call cannot be replayed for another (`test_an_approval_fits_one_call_once`) | approve a method for a time |
| A key's `groups` limit is checked in `dispatch.rs` after the scope check, and `rpc.discover` lists only allowed groups | scopes say what kind of action (read, write); groups say which part of the Engine (`models`, `sessions`), so an owner can give a key chat access without file access (`groups_limit_which_methods_a_principal_calls`) | a list of single method names per key (long, and breaks when a method is added) |
| Bad names, duplicates and missing examples panic at start | a broken registry is found when the Engine starts, not by a client | warn and continue |
| A task is ended by a drop guard, not by the last line of its worker | the last line is not reached when the work panics, and the place of the task was held until its lifetime ended (`a_job_that_panics_fails_and_gives_its_place_back`) | a second spawned task that watches the first |
| A panic inside a method becomes error `-32603` | one broken method must not drop the connection (`dispatch.rs`) | let it propagate |
| A call made with `stop_with_caller` (set only inside the Engine, by an automation step; `#[serde(skip)]`, so a client's `_meta` cannot set it) aborts its method's task when the caller stops waiting; every other call runs to its end | left running, a tool call with its own settings kept its one-off MCP server alive until the tool answered (live, 2026-12-22: the process outlived a 2 s step timeout; with the abort it ended with the step). A client's closed connection must not cut a write method off halfway (`a_call_that_asks_to_stop_with_its_caller_stops_its_method`, `a_client_call_runs_to_its_end_when_the_caller_goes`) | abort every dropped call (a closed HTTP request would stop a write in the middle) |
| A save of an automation by a job (`making.rs`) opens one approval, with the whole text (`asks_itself`, `#[serde(skip)]` like `stop_with_caller`) | the method's own short approval was opened first and taken back at once: whoever read `approvals.list` or `system.events` in between got a question that was already gone, and on a slow Mac the test met it (`a_job_drafts_saves_and_makes_agents_with_the_rights_of_its_user` counts the questions) | take the first approval back faster: it is still sent as an event |
| Events also go into a bounded ring with a `seq`, read by cursor (`system.events`) | a client outside the process (the App) sees a load the CLI or a chat started; the cursor lets it page and long-poll without missing what came in between | a server-sent event stream per client (a second transport beside JSON-RPC, and it loses what came while the client was away) |
| The ring keeps 1024 events, the long poll waits at most 30 s | a load sends about 110 notices (`engine/runtime/src/load_events.rs`), so 1024 holds about 9 loads in well under 1 MB; 30 s stays under common proxy and client timeouts | an unbounded log (memory grows with every load); a file on disk (`models.load_history` already keeps finished loads) |

## Tested

`cargo test --release -p cluaiz-cep` on 2026-11-22 (Windows 11): unit tests 22 passed, integration tests 5
passed. The event tests: `cursor_pages_in_order_and_limit_caps_the_page`,
`a_full_ring_drops_the_oldest_and_seq_keeps_counting`, `wait_returns_early_when_a_notice_arrives`,
`wait_times_out_empty_and_zero_wait_does_not_wait`, `wait_returns_at_once_when_something_is_already_newer`,
`publish_keeps_the_notice_in_the_engine_ring_even_with_nobody_subscribed`,
`subscribers_get_what_is_published_after_they_subscribe` (now looks for its own event name, so events
of parallel tests no longer break it).

Tests: `test_an_approval_fits_one_call_once`, `test_one_approval_may_stay_open_longer`,
`test_expiry_rejection_and_key_order`, `test_a_waiter_gets_the_decision`, `test_spec_requests_and_notifications`,
`test_spec_errors`, `test_meta_is_split_out_and_checked`, `test_limits`, `test_scopes_roots_and_owner_only`,
`test_names`, `test_suggestions_and_schema`, `test_task_lifecycle_and_owner`, `test_cancel_failure_and_limit`,
`test_single_notification_and_batch`, `test_params_errors_show_the_path_and_example`,
`test_scope_roots_and_approval_round_trip`, `test_tasks_panics_and_discovery_document`,
`test_one_approval_covers_every_path_of_the_call`, `groups_limit_which_methods_a_principal_calls` (added 2026-12-07, run in the key security work), `a_call_that_asks_to_stop_with_its_caller_stops_its_method`, `a_client_call_runs_to_its_end_when_the_caller_goes` (added 2026-12-22), and the event tests above.
`cargo test -p cluaiz-cep` on 2026-12-22: 25 unit tests and 5 in `tests/dispatch.rs` passed. On 2026-12-23 the unit tests ran in a crate that includes this source by path: 35 passed.

End to end over HTTP, MCP and the C ABI: `test/cep/` (see [`test/README.md`](../test/README.md)).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| The event ring is lost when the Engine stops | a client that was away across a restart cannot read the events of the old run; `latest_seq` below its cursor tells it to start again from 0 | only if a client needs older events: finished loads are already on disk in `models.load_history` |
