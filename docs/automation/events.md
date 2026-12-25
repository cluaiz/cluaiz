<!-- name: Automation events
description: The fields an engine trigger or an event wait receives in trigger.data. -->

# Events

The Engine sends these events: `task.done`, `task.failed`, `approval.requested`, `approval.decided`, `tool.installed`, `tool.uninstalled`, `model.downloaded`, the chat-model load events (`model.load_started`, `model.load_step`, `model.load_retry`, `model.loaded`, `model.load_failed`, `model.load_refused`, `model.unloaded`), `automation.finished`, `automation.failed` and `engine.started` (from `cep/src/events.rs`). An automation's `emit` travels as the Engine event `automation.event` (`{ name, data, from }`).

## How events move

```mermaid
flowchart LR
    CH["chats"] --> BUS["Automation event bus"]
    MD["model downloads and loads"] --> BUS
    TK["CEP tasks"] --> BUS
    AP["approvals"] --> BUS
    TL["tool installs"] --> BUS
    FL["automation runs: finished, failed, emit"] --> BUS
    BUS --> TR["engine and event triggers:<br/>new runs"]
    BUS --> WS["wait steps:<br/>waiting runs go on"]
```

## Engine events

What an [`engine` trigger](triggers.md#engine) or a [`wait`](steps/wait.md) with `event` can receive.
`trigger.data` (or the wait's output `data`) has these fields:

| Event | When | `data` |
| --- | --- | --- |
| `chat.finished` | A chat answer ended | `chat_id`, `model`, `stop` (`eos`, `limit`, `cancel`), `tokens` |
| `model.downloaded` | A download finished | `model`, `category`, `bytes` |
| `model.load_started` | A chat model starts to load in a planned placement | `model`, `attempt`, `placement`, `n_gpu_layers`, `n_cpu_moe`, `n_ctx`, `vram_planned_gb`, `message` |
| `model.load_step` | A load step: `step` is `weights` (`percent` read), `fallback` (`detail`), `context` or `warmup` | `model`, `attempt`, `step`, `percent`, `detail`, `message` |
| `model.load_retry` | A placement did not load; a smaller one is tried (at most 3 loads) | `model`, `attempt`, placement fields, `detail`, `message` |
| `model.loaded` | A chat model was loaded into memory | `model`, `attempt`, placement fields, `vram_taken_gb`, `ms`, `message` |
| `model.load_failed`, `model.load_refused` | It was not loaded (`refused`: no placement fits) | `model`, placement fields, `detail`, `ms`, `message` |
| `model.unloaded` | A chat model left memory; `detail` is there when its own process crashed (`serving.isolate_models`) | `model`, `ms`, `detail`, `message` |
| `task.done` | A CEP task succeeded | `task_id`, `method` |
| `task.failed` | A CEP task failed | `task_id`, `method`, `error` |
| `approval.requested` | An approval is waiting | `approval_id`, `method`, `principal` |
| `approval.decided` | An approval was answered (`approved`, `rejected`), or its chat was stopped before the answer (`stopped`) | `approval_id`, `status` |
| `tool.installed`, `tool.uninstalled` | A tool was installed or removed | `kind`, `name` |
| `automation.finished` | A run of any automation succeeded | `automation`, `run_id`, `outputs` |
| `automation.failed` | A run of any automation failed | `automation`, `run_id`, `error` |
| `engine.started` | The Engine started | `version` |

An automation's own runs do not start it again through `automation.finished` or `automation.failed` (no loops of one
automation); `filter` on `trigger.data.automation` picks other automations.

Events carry ids and names, not content (no chat text, no file data): an automation that needs content
reads it with a step, under its own permissions.

## Automation events

Events sent with [`emit`](steps/emit-return-fail.md#emit): any name not starting with `engine.`;
`data` is what the step sent; `from` is `{ automation, run_id }`.

## Run events

While a run goes, its CEP task reports these events (`tasks.get` with `after`):

| Event | `data` |
| --- | --- |
| `run.queued` | `run_id`, `position` |
| `run.started` | `run_id`, `trigger` |
| `step.started` | `id`, `place`, `kind`, `item` |
| `step.retrying` | `id`, `attempt`, `error`, `next_at` |
| `step.finished` | `id`, `status`, `ms`, `tokens` (outputs are not in events; read them with `automations.run_get`) |
| `step.output_delta` | `id`, `text`: an `ask` or `agent` answer as it is written, when the run was started with `stream: true` |
| `run.waiting` | `waiting_for` |
| `run.resumed` | `after` (what arrived) |
| `run.finished` | `status`, `outputs` or `error` |

The task's `progress` is `{ steps_done, step }`.
