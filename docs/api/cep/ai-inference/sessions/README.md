<!-- name: Sessions (sessions.*)
description: The event log the Engine keeps for every session with a session_id and the Chat Map built from it: cards, index and recall. -->

# Sessions (`sessions.*`)

The Engine keeps an event log for every session sent with a `session_id` (and not `temporary_chat`), and builds a Chat Map from it: one card per message, episodes, open tasks and a graph. Recall in a session, and the `sessions.*` methods, read them. The chat request side is in [Chat Completions](../../../inference/chat_completions.md#chat-event-log).

```mermaid
flowchart LR
    Req["/v1/chat/completions with session_id"] --> Log["Event log (JSONL, per session)"]
    Idle["Idle-time jobs (context.jobs)"] -->|"card_enrichment, episode_summary"| Log
    Log --> Map["Chat Map: cards, episodes, tasks, graph"]
    Map --> Recall["Recall in the next requests"]
    Log --> Events["sessions.events / sessions.export"]
    Map --> Search["sessions.index / sessions.search / sessions.item"]
```

| Method | Does |
|---|---|
| [`sessions.create`](sessions.create.md) | A new session with an id made by the Engine |
| [`sessions.events`](sessions.events.md) | The session's event log, oldest first, a page at a time |
| [`sessions.index`](sessions.index.md) | The Chat Map: cards (no message text), episodes, tasks, graph |
| [`sessions.search`](sessions.search.md) | Messages of a session that fit a query, or text from other sessions |
| [`sessions.item`](sessions.item.md) | The exact message behind a reference `m:<position>` |
| [`sessions.export`](sessions.export.md) | Events and cards as one JSON document |
| [`sessions.import`](sessions.import.md) | An app that keeps the session itself gives it back (RAM only) |
| [`sessions.delete`](sessions.delete.md) | Removes everything the Engine keeps about a session |
| [`sessions.grants`](sessions.grants.md) / [`sessions.revoke_grants`](sessions.revoke_grants.md) | Tools allowed in the session without asking |

## Who may open a session

Session ids are made by the Engine: `sessions.create` answers with a new id
(`s_<yyyymmdd>_<hhmmss>_<4 random>`), and a client sends that id in later calls.

A session's header names its owner and organisation. A session made through `sessions.create`, `sessions.set_header` or
`sessions.put_messages` becomes the caller's, in the caller's personal organisation
(`org_<user>`); a session that names no owner is the local user's (`u_owner`). `sessions.set_header`
moves it into another organisation the caller belongs to (`org_id`) and shares it: `share: owner`
(default), `members` (the users in `members`) or `org` (every member). An admin of the organisation
may open all of its sessions. Every `sessions.*` method answers `session_not_found` for a session the
caller may not open, and `sessions.list` and recall across sessions leave such sessions out.
Organisations and members: [`orgs.*`](../../system/orgs/), [`users.me`](../../system/users/users.me.md).

## Listing sessions by project, parent and kind

[`sessions.list`](sessions.list.md) filters by `project_id`, `org_id`, `parent` and `kind`. A header's
`kind` is `chat` (also when a header has none), `agent`, `run` or `automation`; `parent` names the
session it belongs to. An automation keeps its own session `auto_<project key>_<name>`, and each run
is a session inside it (`auto_<project key>_<name>/runs/<run_id>`, `parent` the automation's
session), so `{"parent": "auto_office-report_daily"}` lists the runs and chats of that automation and
`{"kind": "chat"}` lists chats only. Nested sessions are listed with the rest, and the access rules
above apply to every row.

## Where a session is kept (`storage`)

A chat request's `storage` decides where the Engine keeps the session:

| `storage` | Event log, ledger, saved KV | Use |
| --- | --- | --- |
| `engine` (default) | On disk under `<CLUAIZ_HOME>` | The Engine is the memory |
| `external` | In RAM only; nothing of the session is written to disk | The app keeps the session (its own files or database) |
| `none` | Nothing (same as `temporary_chat: "lite"`) | Private sessions |

With `external`, every answer carries every event the app has not had yet: `memory_events` in the
non-streaming response, and in the closing stream chunk (the one with `engine`). That is what the
request and the answer added, and what was added after the previous answer: the model's idle-time
card (`card_enrichment`) is written after an answer, so it comes with the next one (or at once from
[`sessions.events`](sessions.events.md)). Each event goes out once; the app stores them. A note
the model makes with `remember` is a `note` event of the session (`text`, `scope`, `status`, `by`,
`source`) and is not kept by the Engine; the app shows it, keeps it, and can put the notes it wants
into its system message. After an Engine restart (RAM is empty) the app sends the events back with
[`sessions.import`](sessions.import.md) (`{"events": [...]}`, at most 200,000), and recall, the Chat Map
and the event endpoints work again. The session's KV is not saved to disk.

Measured (2026-10-24, isolated server): two turns with `storage: "external"` left no file of the
session on disk (no event log, ledger or saved KV); after a restart and an import of the 4 collected
events, `history_mode: "none"` recalled "vega" and port 6060 from them. 2026-10-25
(`memory_journeys.py` EXT1): the card of the first turn and a `remember` note came in the second
answer's `memory_events`, each event once, with no session folder and no note in the Engine's notes
file.

## Export format (for apps and their databases)

[`sessions.export`](sessions.export.md) and `memory_events` use the same event shape, so an app can
keep a session in any store (files, SQLite, another database, …) on its side; the Engine itself never links
a database.

```json
{ "format": "cluaiz-chat-export", "version": 1, "session_id": "my-session",
  "events": [ { "v": 1, "id": "ev_…", "session": "my-session", "seq": 1, "ts": "2026-10-24T05:23:01.000Z",
                "kind": "message", "role": "user", "text": "…", "pos": 0, "key": "h:…", "source": "client" } ],
  "cards": [ { "…": "derived; can always be rebuilt from the events" } ] }
```

| Field | Meaning |
| --- | --- |
| `v` | Event format version (1) |
| `id`, `seq`, `ts` | Unique id, order in the session (from 1), time (RFC 3339, UTC) |
| `kind` | `message`, `message.edited`, `message.retracted`, `tool_call`, `tool_result`, `approval`, `context_edit`, `card_enrichment`, `card_enrichment_failed`, `episode_summary`, `episode_summary_failed`, `task`, `grant`, `note` (external sessions) |
| `pos` | Position of a message in the visible transcript (message kinds) |
| `source` | `client`, `engine` or `app-import` (message kinds) |

Keep every event in order; `cards`, episodes, tasks and the graph are derived and are rebuilt from
the events after an import. Fields an event kind does not know are kept as they are.

## The Engine as the transcript (`history: "engine"`)

With `history: "engine"` (and `storage: "engine"`) the client sends only the new message and the
Engine keeps the transcript, so the App does not need its own copy:

1. Send each new user message with `session_id` and `history: "engine"`.
2. Show a session from [`sessions.events`](sessions.events.md): fold `message`, `message.edited` (replaces
   the message at the same `pos`) and `message.retracted` (removes it), in `seq` order; tool steps
   are the `tool_call` / `tool_result` events just before an answer.
3. Deleting a session: [`sessions.delete`](sessions.delete.md).
