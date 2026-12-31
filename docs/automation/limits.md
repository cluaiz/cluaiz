<!-- name: Automation limits and concurrency
description: The settings that cap runs, steps, time and parallel work for every automation. -->

# Limits and concurrency

## `limits`

```mermaid
flowchart LR
    RUN["a run's time"] --> RT["running: steps working"]
    RUN --> WT["waiting: wait, approve, retry delays"]
    RT --> TO["counts toward limits.timeout"]
    WT --> MW["counts toward limits.max_wait"]
```

```yaml
limits: { timeout: 30m, max_wait: 3d, max_steps: 5000, max_parallel: 8, result_in_memory: 4MB }
```

| Field | Default | Most | Meaning |
| --- | --- | --- | --- |
| `timeout` | `1h` | `7d` | Running time of the whole run (time spent waiting does not count). At the limit, steps still going are cancelled and the run fails with kind `limit` |
| `max_wait` | `7d` | `90d` | Total time a run may spend waiting (`wait`, `approve`, retries) |
| `max_steps` | `10000` | `1000000` | Steps run, counting each item of `each` and each round of `repeat` |
| `max_parallel` | `4` | `64` | Steps of this run doing work (`tool`, `call`, `ask`, `agent`, `code`) at the same time, across all its branches and items |
| `result_in_memory` | `1MB` | `16MB` | A value larger than this is kept as a file reference |

A value above the "Most" column is lowered to it.

## Concurrency

```mermaid
flowchart TD
    NEW["a trigger fires"] --> G{"a run of this automation<br/>is running or waiting?"}
    G -- no --> START["run starts"]
    G -- yes --> M{"concurrency"}
    M -- queue --> Q["new run queued,<br/>starts when the earlier ends"]
    M -- skip --> D["event dropped, counted"]
    M -- replace --> R["earlier run cancelled,<br/>new run starts"]
    M -- parallel --> P["both run"]
```

What happens when a trigger fires while a run of the same automation is still going (`running` or
`waiting`):

| `concurrency` | Effect |
| --- | --- |
| `queue` (default) | The new run waits (`queued`) and starts when the earlier one ends. At most 100 queued, then new events are dropped and counted |
| `skip` | The new event is dropped; the trigger's record counts it |
| `replace` | The running one is cancelled; the new one starts |
| `parallel` | Both run |

The object form `concurrency: { mode: queue }` means the same as `concurrency: queue`.

Manual runs (`automations.run`) follow the same rule unless `concurrency: parallel` is passed in the call.

## Durations and sizes

| Kind | Form | Examples |
| --- | --- | --- |
| Duration | A number and `ms`, `s`, `m`, `h`, `d` | `500ms`, `30s`, `10m`, `2h`, `7d`, `1h30m` |
| Size | A number and `B`, `KB`, `MB`, `GB` (1024-based) | `512KB`, `4MB` |
| Time | RFC 3339 | `2026-12-01T09:00:00+05:30` |

## Retention

Each automation keeps its newest 200 runs, for at most 30 days. Older ones are removed when a run of that
automation ends. Runs that are `running` or `waiting` are never removed. The values kept for
`changed`/`previous` and `idempotency_key` are kept apart and are not removed with runs.
