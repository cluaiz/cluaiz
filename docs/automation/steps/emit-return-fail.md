<!-- name: Steps emit, return, fail
description: Send an event other automations can start on or wait for, end an automation with a value, or fail it on purpose. -->

# `emit`, `return`, `fail`

## `emit`

```mermaid
flowchart LR
    EM["emit: order.saved"] --> BUS["Automation event bus"]
    BUS --> F1["automations with an event trigger"]
    BUS --> W1["runs waiting for this event"]
    BUS -. not back to .-> SELF["the same run"]
```

Sends an event that other automations can start on ([`event` trigger](../triggers.md#event)) or wait for
([`wait`](wait.md)).

```yaml
- emit: order.saved
  with: { id: "${{ steps.saved.output.id }}", total: "${{ steps.saved.output.total }}" }
```

| Field | Type | Meaning |
| --- | --- | --- |
| `emit` | string | The event's name: letters, digits, `.`, `-`, `_`. Names starting with `engine.` are reserved |
| `with` | any | The event's data (at most 1 MB) |

- Output: `{ name, delivered }`, where `delivered` is how many automations have an `event` trigger for it
  (runs waiting for it with `wait` are not counted).
- Delivery is on this machine only. An event is not stored: automations that are disabled when it is sent
  do not get it later.
- The event's `from` is `{ automation, run_id }` of this run. A run does not receive its own events.

## `return`

Ends the run with these outputs. Steps after it do not run (status `skipped`).

```yaml
- return:
    summary: "${{ steps.short.output }}"
    count: "${{ steps.rows.output.total }}"
```

| Field | Type | Meaning |
| --- | --- | --- |
| `return` | any | The run's outputs; replaces the automation's `outputs` |

Inside a branch or loop, `return` still ends the whole run. The run's status is `succeeded`.

## `fail`

```mermaid
flowchart LR
    F["fail: message, kind"] --> ERR["run failed with that kind"] --> OE["automation on_error steps"]
```

Ends the run with an error, as a failed step would. The automation's `on_error` steps run.

```yaml
- when: { empty: { var: steps.orders.output } }
  fail: "No orders found for ${{ inputs.day }}"
  kind: no_data
```

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `fail` | string | - | The message |
| `kind` | string | `failed` | The error kind recorded (letters, digits, `_`), for `on_error` and for `retry.on` in a parent automation |
| `details` | any | - | Kept in `error.details` |
