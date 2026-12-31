<!-- name: Runs and records
description: The shape of an automation run record returned by automations.runs, automations.run_get and a automations.run task. -->

# Runs and records

## The run object

`automations.runs`, `automations.run_get` and `tasks.result` of a `automations.run` task return runs in this shape. A caller sees the runs of the projects it may open: its own, and those of an organisation it is a member of.

```json
{
  "run_id": "run_8f2c51d0",
  "automation": "support-reply",
  "project": "~/work/reports",
  "hash": "sha256:4b1e…",
  "status": "waiting",
  "trigger": { "id": "webhook_0", "kind": "webhook", "at": "2026-11-10T18:02:11+05:30" },
  "inputs": {},
  "outputs": null,
  "error": null,
  "waiting_for": { "kind": "approval", "step": "ok", "approval_id": "ap_19d0…", "until": "2026-11-10T22:02:12+05:30" },
  "created_at": "2026-11-10T18:02:11+05:30",
  "started_at": "2026-11-10T18:02:11+05:30",
  "finished_at": null,
  "running_ms": 4120,
  "steps_done": 3,
  "task_id": "task_77e1…",
  "parent": null,
  "rerun_of": null,
  "dry_run": false,
  "attempt": 0,
  "owner": "u_owner",
  "made_by": "u_owner"
}
```

| Field | Meaning |
| --- | --- |
| `run_id` | `run_` and 8 or more hex characters; unique on this machine |
| `automation` | The automation's name |
| `project` | The folder the automation is in |
| `hash` | The hash of the automation file the run used; a run keeps using that version even if the file changes |
| `status` | `queued`, `running`, `waiting`, `succeeded`, `failed`, `cancelled` |
| `trigger` | `id`, `kind`, `at`; the full trigger data is in `automations.run_get` |
| `inputs`, `outputs` | The run's inputs; its outputs once `succeeded` |
| `error` | The [error object](errors.md#the-error-object) when `failed` |
| `waiting_for` | When `waiting`: `kind` (`approval`, `time`, `event`, `webhook`, `retry`, `slot`), the step, and until when |
| `running_ms` | Running time so far (waiting not counted) |
| `steps_done` | Steps finished (all kinds) |
| `task_id` | The CEP task of the run, for `tasks.get` and `tasks.cancel` |
| `parent` | `{ run_id, step }` when started by a `run` step |
| `rerun_of` | The id of the earlier run, for `automations.rerun_from` |
| `dry_run` | `true` for test runs |
| `attempt` | How many times the run was resumed after a restart |
| `owner` | The user who saved the automation; the run acts as this user. Left out when it is not known |
| `made_by` | The user who started the run; left out when nobody did (a schedule, a file, a poll) |
| `folder` | The folder of the automation's file when the run started; left out when it is not known |

## Step records

`automations.run_get` returns one record per step that started (and per item of `each`, per round of
`repeat`):

```json
{
  "id": "summary",
  "place": "steps[2]",
  "kind": "ask",
  "status": "succeeded",
  "item": null,
  "attempts": [
    { "started_at": "2026-11-10T18:02:12+05:30", "ms": 3120, "error": null }
  ],
  "input": { "ask": "Summarise …", "with": { "document": { "$file": "auto_…/runs/run_…/files/text.output.json", "bytes": 2210488 } } },
  "output": "Five lines …",
  "error": null,
  "tokens": { "prompt": 1830, "completion": 142 },
  "model": "qwen3-4b",
  "detail": { "thinking": null, "first_token_ms": 410 }
}
```

| Field | Meaning |
| --- | --- |
| `id`, `place` | The step's id (or generated id) and where it is in the file |
| `kind`, `status` | As in [Steps](steps/README.md#step-statuses), plus `reused` (an `idempotency_key` hit) and `unknown` (stopped mid-call) |
| `item` | `{ index }` inside `each`, `{ round }` inside `repeat`, `{ branch }` inside `parallel` |
| `attempts` | Each attempt's start, time and error |
| `input` | The step's fields with references resolved; secrets as `env:NAME`; large values as file references |
| `output` | The kept output, or a file reference; masked with `secret_output` |
| `tokens`, `model` | For `ask` and `agent` |
| `detail` | By kind: an agent's rounds, a tool's raw answer size, a sub-run's id, a wait's event |

## Run sessions

```mermaid
sequenceDiagram
    participant R as Runner
    participant J as run session events
    participant F as files folder
    R->>J: run created
    R->>J: step started
    R->>F: large output written
    R->>J: attempt ended, step finished
    Note over R,J: each line is flushed before the next step starts
    R->>J: run ended
```

Every automation has a session `auto_<project key>_<name>` (kind `automation`) in the Engine's
memory, `~/.cluaiz/memory/sessions/`. Its `state/` folder keeps what the automation remembers between
runs: the owner's settings (enabled, confirmed permissions), `changed` / `previous` values,
idempotency keys and what triggers keep. Each run is a session inside it,
`auto_<project key>_<name>/runs/<run_id>` (kind `run`):

| File | Holds |
| --- | --- |
| `session.json` | The session header: kind `run`, `parent` (the automation's session), `automation`, owner and organisation, and `run`, the run object, rewritten when the status changes |
| `events.jsonl` | One event per line, appended: `run_created` (with the automation as the run used it, the version `hash` names, and the whole trigger), step started, attempt ended, step finished, waiting, resumed, ended |
| `files/` | Large values and files steps produced, named `<step>.<what>` |

Events are made durable before the next step starts, so the log is never behind the run by more
than the step in progress. A run reads like any other session (`sessions.events`), and it is kept
wherever the session store keeps sessions.

## After a restart

```mermaid
flowchart TD
    S["Automation starts"] --> READ["read runs that were queued,<br/>running or waiting"]
    READ --> Q["queued: queued again in order"]
    READ --> WT["waiting for a time:<br/>wait the rest, or go on"]
    READ --> WE["waiting for approval, event,<br/>webhook: keep waiting"]
    READ --> RN["running"]
    RN --> DONE["finished steps kept"]
    RN --> MID{"step was mid-call<br/>and has an idempotency_key?"}
    MID -- yes --> UNK["unknown: owner chooses"]
    MID -- no --> REP["run that step again"]
```

When Automation starts, it reads the runs that were `queued`, `running` or `waiting`:

| The run was | Then |
| --- | --- |
| `queued` | It is queued again, in the same order |
| `waiting` for a time | It waits for the rest of the time (or goes on if the time passed) |
| `waiting` for an approval, event or webhook | It keeps waiting; the approval is shown again |
| `running` | Finished steps are kept. Steps that had started are run again, except a step with an `idempotency_key`, which is marked `unknown` and waits for the owner (see [Doing a thing once](errors.md#doing-a-thing-once-idempotency_key)) |

`trigger.by`, `run.attempt` (how many times the run has been resumed) and the run's events record
each resume.

## Progress while a run goes

A run is a CEP task. `tasks.get` with `after` returns its events since a cursor; the events are
listed in [Events](events.md#run-events). An application can show a run live by polling `tasks.get`
every `poll_ms`.
