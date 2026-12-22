<!-- name: Automation triggers
description: What starts an automation: time, file, webhook, event or call triggers and their fields. -->

# Triggers

`tool` offers automations to MCP clients, to chats and to the coding agent.

`on` is a list. Each item is one trigger: **one kind key**, plus the [fields every trigger may
have](#fields-every-trigger-may-have). An automation may have several triggers; any of them starts a run.

```yaml
on:
  - schedule: "0 9 * * 1-5"
  - file: { path: "~/Inbox", glob: "*.csv" }
    filter: { gt: [{ var: trigger.size }, 0] }
```

An automation can always be started by hand (`automations.run`, `cluaiz automation run`), with or without triggers.
Triggers are active only while the automation is enabled (`automations.enable`, `automations.disable`).

## Fields every trigger may have

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `id` | string | The kind and its position (`schedule_0`) | Names the trigger in records (`trigger.id`) |
| `filter` | expression | - | Checked with `trigger` filled in; false means no run and nothing recorded except a counter |
| `dedupe` | string with references | - | Two events whose `dedupe` value is the same start one run |
| `dedupe_for` | duration | `24h` | How long a `dedupe` value is remembered |
| `inputs` | object | - | The run's inputs; values may refer to `trigger` (`"${{ trigger.body.repo }}"`) |
| `enabled` | boolean | `true` | Turns this one trigger off without removing it |

Order of checks when an event arrives: `enabled` → the kind's own rules (secret, glob…) → `filter` →
`dedupe` → `concurrency` → a run is created.

## The path of an event

```mermaid
flowchart TD
    EV["An event arrives"] --> EN{"automation and trigger<br/>enabled?"}
    EN -- no --> X1["Ignored"]
    EN -- yes --> KR{"the kind's own rules pass?<br/>secret, glob, new items"}
    KR -- no --> X2["Refused, counted on the trigger"]
    KR -- yes --> FI{"filter is true?"}
    FI -- no --> X3["No run, counted"]
    FI -- yes --> DD{"dedupe value seen<br/>within dedupe_for?"}
    DD -- yes --> X4["Duplicate, no run"]
    DD -- no --> CC{"a run of this automation<br/>already going?"}
    CC -- no --> RUN["Run starts"]
    CC -- "yes: queue" --> Q["Run waits: queued"]
    CC -- "yes: skip" --> X5["Dropped, counted"]
    CC -- "yes: replace" --> RP["Old run cancelled, new run starts"]
    CC -- "yes: parallel" --> RUN
```

## Every trigger at a glance

| Kind | Starts a run when | `trigger` holds |
| --- | --- | --- |
| [`manual`](#manual) | Someone or something starts it | `kind`, `by` |
| [`schedule`](#schedule) | A cron time comes | `kind`, `at`, `scheduled_for` |
| [`every`](#every) | An interval passes | `kind`, `at` |
| [`webhook`](#webhook) | An outside request arrives | `kind`, `method`, `headers`, `query`, `body`, `remote` |
| [`poll`](#poll) | A tool's answer is new | `kind`, `output`, `previous`, `new_items` |
| [`file`](#file) | A file appears, changes or goes | `kind`, `path`, `name`, `extension`, `event`, `size`, `modified_at` |
| [`engine`](#engine) | Something happens in the Engine | `kind`, `event`, `data`, `at` |
| [`event`](#event) | Another automation sends an event | `kind`, `name`, `data`, `from` |
| [`tool`](#tool) | The automation is called as a tool | `kind`, `caller` |
| [`startup`](#startup) | Automation starts (with the Engine) | `kind`, `at` |

Every `trigger` also has `id` (the trigger's id) and `at` (when the event arrived, RFC 3339).

## `manual`

```yaml
on: [{ manual: {} }]
```

Listing `manual` is optional; it documents that the automation is meant to be started by hand and lets
`automations.list` show it. `trigger.by` is who started it: `cli`, `cep`, `agent`, `app`, `mcp`, or
`rerun` for `automations.rerun_from`.

## `schedule`

```mermaid
flowchart LR
    C["cron line + timezone"] --> NX["next time"]
    NX --> J["+ jitter"] --> RUN["run, trigger.scheduled_for"]
    OFF["Automation was off"] --> CU{"catch_up"}
    CU -- skip --> NONE["nothing"]
    CU -- once --> ONE["one run"]
    CU -- all --> MANY["one run per missed time"]
```

```yaml
- schedule: "30 8 * * 1-5"      # 08:30, Monday to Friday
  catch_up: once
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `schedule` | string | - | Five fields: minute, hour, day of month, month, day of week. `*`, lists (`1,15`), ranges (`1-5`), steps (`*/10`); day names `mon`–`sun` and month names `jan`–`dec` |
| `timezone` | string | The automation's `timezone` | IANA name |
| `catch_up` | `skip`, `once`, `all` | `skip` | Times missed while Automation was off or the automation disabled: none, one run for all of them, or one run each (at most 100) |
| `jitter` | duration | `0s` | A random delay up to this long, so many automations at 09:00 do not start together |

`trigger.scheduled_for` is the planned time; `trigger.at` is when the run was created. Across a
daylight-saving change, a time that does not exist is skipped and a time that happens twice runs once.

## `every`

```yaml
- every: 15m
  starting: "2026-11-11T08:00:00+05:30"
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `every` | duration | - | At least `1m` |
| `starting` | time | When the automation is enabled | The first time |
| `catch_up` | `skip`, `once`, `all` | `skip` | As for `schedule` |

The next time is counted from the planned time, not from the end of the last run, so runs do not
drift. With `concurrency: skip`, a run still going at the next time means that time is skipped.

## `webhook`

```mermaid
sequenceDiagram
    participant S as Outside service
    participant E as Automation
    participant R as Run
    S->>E: POST /v1/hooks/automation, with secret or signature
    E->>E: check secret, size, filter, dedupe
    alt respond: accepted
        E-->>S: 202 with run_id
        E->>R: start
    else respond: result
        E->>R: start and wait up to respond_timeout
        R-->>E: outputs
        E-->>S: 200 with outputs
    end
```

```yaml
- webhook:
    secret: env:SHOP_HOOK
    signature: hmac-sha256
    respond: accepted
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `secret` | `env:NAME` |, (required) | The secret callers must prove they have |
| `signature` | `header`, `hmac-sha256` | `header` | `header`: the request carries the secret in `X-Cluaiz-Hook-Secret`. `hmac-sha256`: the request carries `X-Cluaiz-Signature: sha256=<hex>`, the HMAC of the raw body with the secret (as GitHub and many shops send) |
| `signature_header` | string | `X-Cluaiz-Signature` | Another header name for the signature, such as `X-Hub-Signature-256` |
| `methods` | list | `["POST"]` | Allowed HTTP methods |
| `respond` | `accepted`, `result` | `accepted` | `accepted`: answer `202` with the run id at once. `result`: wait for the run (up to `respond_timeout`) and answer with its outputs |
| `respond_timeout` | duration | `30s` | For `respond: result`; after it, `202` with the run id |
| `max_body` | size | `1MB` | Larger bodies get `413` and start nothing |

The address is `POST /v1/hooks/<automation name>` (`/v1/hooks/<automation name>/<trigger id>` when an automation has
several webhooks). The full contract, answers and errors: [Webhooks](webhooks.md).

`trigger.body` is the parsed body: JSON as JSON, form data as an object, other content as text.
`trigger.headers` has lower-case names; the secret and signature headers are removed.
`trigger.remote` is the caller's address.

The webhook's body is outside content. See [Permissions and security](permissions.md#outside-content-and-ai-steps).

## `poll`

```mermaid
flowchart LR
    T["every N minutes"] --> CALL["run the tool"]
    CALL -- answer --> CMP{"new compared<br/>with the last answer?"}
    CMP -- yes --> RUN["run with trigger.output,<br/>previous, new_items"]
    CMP -- no --> W["wait for the next time"]
    CALL -- fails --> ERR["recorded on the trigger,<br/>tried again next time"]
```

```yaml
- poll:
    tool: mcp:mail/unread
    with: { folder: INBOX }
    every: 5m
    new_when: new_items
    key: id
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `tool` or `call` | node | - | What to run each time (as in a [`tool`](steps/tool.md) or [`call`](steps/call.md) step) |
| `with` | object | `{}` | Its input |
| `every` | duration | - | At least `1m` |
| `new_when` | `changed`, `new_items`, expression | `changed` | `changed`: the output differs from the last one. `new_items`: the output is a list (or has one at `items`) and some items were not seen before. An expression: checked with `trigger.output` and `trigger.previous` |
| `items` | path in the output | The output itself | Where the list is, for `new_items` |
| `key` | path in an item | The whole item | What makes an item the same item, for `new_items` |
| `first` | `skip`, `run` | `skip` | On the first poll there is nothing to compare: `skip` only remembers the answer; `run` starts a run |

`trigger.output` is the latest answer, `trigger.previous` the one before, `trigger.new_items` the
items not seen before (for `new_items`). Seen keys are remembered (the last 10,000). A
poll that fails is recorded on the trigger (`automations.get` shows it) and tried again at the next time;
it does not start a run.

## `file`

```mermaid
flowchart LR
    FS["file created, changed or removed"] --> G{"matches glob<br/>and not ignored?"}
    G -- no --> X["ignored"]
    G -- yes --> DB["wait until it stops changing<br/>debounce"]
    DB --> RUN["run with trigger.path, name, event"]
```

```yaml
- file:
    path: "~/Downloads"
    glob: "*.pdf"
    events: [created]
    recursive: false
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | folder | - | Inside the automation's `permissions.folders` |
| `glob` | string | `*` | Matched against the file name (`*.pdf`), or the path below `path` with `recursive` (`**/*.md`) |
| `events` | list of `created`, `changed`, `removed` | `[created]` | |
| `recursive` | boolean | `false` | Include sub-folders |
| `debounce` | duration | `2s` | Wait until the file has not changed for this long, so a file still being written is not read half-way |
| `ignore` | list of globs | Hidden and temporary files (`.*`, `*.tmp`, `*.part`, `~*`) | Never start a run |

`trigger.path` is the full path, `trigger.name` the name without the extension, `trigger.extension`
without the dot, `trigger.size` in bytes (`null` for `removed`). A file moved in counts as `created`.
Events while Automation was off are not replayed; on start, Automation does not treat existing files
as new.

## `engine`

```yaml
- engine: model.downloaded
- engine: chat.finished
  filter: { contains: [{ var: trigger.data.model }, "qwen"] }
```

`trigger.event` is the event's name and `trigger.data` its data. The events and their data are
listed in [Events](events.md#engine-events).

## `event`

```yaml
- event: order.saved
```

Starts when an automation runs an [`emit`](steps/emit-return-fail.md#emit) step with this name.
`trigger.data` is the emitted data; `trigger.from` is `{ automation, project, run_id }` of the sender (`project` is its folder); `trigger.hops` counts the events that led to this one (a chain of automations starting each other stops at 8). A
automation never starts on its own events, so an event cannot start the automation that sends it again and
again.

## `tool`

```mermaid
sequenceDiagram
    participant C as Agent, chat or MCP client
    participant E as Automation
    participant R as Run
    C->>E: call automation:name with inputs
    E->>E: confirm with the person, if confirm is on
    E->>R: run
    alt the run ends
        R-->>C: outputs
    else the run waits for approval
        E-->>C: run_id, status waiting
    end
```

```yaml
- tool:
    description: "Release notes from the commits since the last tag"
    confirm: auto
```

`confirm` is only about calls from outside. Runs from schedules, webhooks, files and the other
triggers never wait for the owner, whatever the owner's security mode; the owner confirmed the
automation's permissions once, when it was saved. An automation waits for a person only at the `approve`
steps (and `approve_before`) its author wrote.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `description` | string | The automation's `description` | What a calling model reads |
| `title` | string | The automation's name | Shown in tool lists |
| `confirm` | boolean or mode | `sandboxed` | Whether the owner is asked (an approval) before a call runs the automation. `true`: always. `false`: never. A mode: `strict` always, `sandboxed` when the automation changes something (it runs tools, calls a method that is not read-only, or reaches the network), `full_access` never, `auto` as the owner's agent security mode (`agent_security_mode`) is at the time of the call |

An enabled automation with a `tool` trigger, valid and with its permissions confirmed, is offered as a
tool, in three places. Its parameters are the automation's `inputs` (an input without a `default` is
required); its title and description are the trigger's, else the automation's.

| Where | Name | When it is offered | Who is asked when `confirm` says so |
| --- | --- | --- | --- |
| MCP clients (`POST /mcp`, `cluaiz mcp-server`) | `automation.<name>` | Always, next to the Engine's methods; the automations of the current folder | The owner, with an approval (`approvals.list`), open five minutes; no answer is a no |
| Chats (the App, `/v1/chat/completions`) | `automation_<name>` (function names cannot hold a `.`) | When the message fits the automation's name, title or description, as installed tools are matched (at most five per message); once offered, it stays offered for the rest of the chat, so the tool list in the prompt does not change and the KV cache is reused. A chat in a project (`project_id`, or the project the chat was last used in) is offered that project's automations; a chat outside a project, the current folder's | The owner, on the chat's approval card |
| The coding agent (`cluaiz agent`) | `automation_<name>` | While a server answers (automations run there); with no server, none | The person at the terminal, as for other calls (`--allowed-tools "automation:<name>"` allows it). A run with nobody to ask is not offered such an automation |

A call from an MCP client or a chat checks the arguments against `inputs` and starts a run
through the trigger's `filter` and `dedupe`; the run's inputs are the arguments, unless the
trigger has its own `inputs`. The coding agent runs the automation with `automations.run` (as the owner), so
`filter` and `dedupe` do not apply to its calls. `trigger.caller` is `{ kind: "mcp" | "chat" |
"agent", chat_id }` and `trigger.arguments` the arguments.

A call waits for the run and answers `{ run_id, status: "succeeded", outputs }`; a failed run is
an error result with the run's error. A run that waits for a person (`approve`, `wait`) answers
at once with `{ run_id, status: "waiting", waiting_for }`; it goes on, and `automations.run_get` shows
how it ends.

## `startup`

```yaml
- startup: {}
```

Runs once each time Automation starts, after the automations are loaded and the scheduler is running.
Useful for checks and catching up. Not run again when an automation is enabled while Automation runs.
