<!-- name: Step run: another automation
description: The run step: starts another saved automation with inputs and keeps its result. -->

# `run`: another automation

```yaml
- id: report
  run: weekly-report
  with: { team: "${{ inputs.team }}" }
```

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `run` | string |, (required) | The other automation's name |
| `project` | string | Current project | Registered destination project id |
| `with` | object | `{}` | Its inputs, checked against its `inputs` |
| `wait` | boolean | `true` | `true`: wait for it and use its outputs. `false`: start it and go on; the output is `{ run_id }` |
| Common fields | | | |

```mermaid
sequenceDiagram
    participant P as This run
    participant C as The other automation's run
    P->>C: start with inputs, as a manual run
    Note over C: its own permissions, limits and record, parent points back
    alt wait: true
        C-->>P: outputs, or its error
    else wait: false
        Note over P: goes on with run_id
    end
```

## Behaviour

- The other automation runs as its own run, with its own record (`parent` points to this run), its own
  `permissions` and its own `limits`. It does not get this automation's permissions.
- Its triggers do not matter: `run` starts it as a manual run (`trigger.by` is `automation`).
- Output: its outputs (its `return`, or its `outputs`).
- A failed sub-run fails this step with the sub-run's error kind; `error.details.run_id` points to it.
- Cancelling this run cancels a sub-run it waits for.
- An automation cannot run itself, directly or through others (checked when it runs; the step fails with
  `permission`). Nesting is limited to 8 levels.

For a different project, the source needs the exact destination id in
`permissions.projects`. The destination needs the source id in
`permissions.run_from`. Both grants must be confirmed. Grants and project
access are checked again before child steps, including after a wait or restart.
The child uses its own credentials and permissions. Cross-organisation calls
are denied. Parent history includes project, automation and run id; cycle
checks use both project and automation name.
