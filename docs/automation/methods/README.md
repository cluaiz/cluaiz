<!-- name: Automation methods
description: The methods applications use to save, check, run and read automations. -->

# Automation methods

Applications save, check, run and read automations through these methods. They are Automation's methods, not the Engine's, but they are called at the same `POST /v1/cep` address in the same JSON-RPC form, so they use the same authentication, scopes, approvals, tasks and audit log. The automation file and how runs behave: [Automation](../README.md). Outside services start automations through the [webhook route](../webhooks.md), which is not JSON-RPC.

| Method | Scope | Runs as | Summary |
|---|---|---|---|
| [`automations.disable`](automations.disable.md) | write | sync | Turns an automation's triggers off; runs in progress go on unless cancelled |
| [`automations.draft`](automations.draft.md) | exec | task | Writes an automation from a description, using only what is installed; checks it and can test it; does not save |
| [`automations.enable`](automations.enable.md) | write | sync | Turns an automation's triggers on; confirms new permissions of a changed file |
| [`automations.explain`](automations.explain.md) | read | sync | An automation in plain words: what starts it, what each step does, what it may touch |
| [`automations.fix`](automations.fix.md) | exec | task | Proposes a change to an automation from a failed run or from validation problems; does not save |
| [`automations.get`](automations.get.md) | read | sync | One automation: its summary, its file as text and as JSON, and its triggers' state |
| [`automations.list`](automations.list.md) | read | sync | The automations of the project and the user, with their state and last run |
| [`automations.nodes`](automations.nodes.md) | read | sync | Everything a step can run here: installed tools and CEP methods with their input and output schemas; plus step kinds, triggers and operators |
| [`automations.remove`](automations.remove.md) | write | sync | Removes an automation file, and its runs unless kept |
| [`automations.rerun_from`](automations.rerun_from.md) | exec | task | Starts a new run that reuses the outputs before one step of an earlier run and runs from that step |
| [`automations.run`](automations.run.md) | exec | task | Starts a run of an automation (a task): by hand, as a test with sample data, or without side effects |
| [`automations.run_get`](automations.run_get.md) | read | sync | One run with its trigger data and every step's record: input, output, attempts, tokens |
| [`automations.runs`](automations.runs.md) | read | sync | Runs of one automation or of all automations, newest first, page by page |
| [`automations.save`](automations.save.md) | write | sync | Saves a new automation, or replaces one; asks the owner to confirm the permissions it needs |
| [`automations.schema`](automations.schema.md) | read | sync | The JSON Schema of the automation file, for editors, applications and models |
| [`automations.validate`](automations.validate.md) | read | sync | Checks an automation without saving it: problems with their place in the file, the permissions it needs, and the automation with defaults filled in |

## Which method for which job

```mermaid
flowchart LR
    NODES["automations.nodes<br/>automations.schema"] --> DRAFT["automations.draft<br/>or an editor"]
    DRAFT --> VAL["automations.validate"]
    VAL --> SAVE["automations.save"]
    SAVE --> EN["automations.enable"]
    EN --> RUN["trigger or automations.run"]
    RUN --> SEE["automations.runs<br/>automations.run_get"]
    SEE -- failed --> FIX["automations.fix"]
    FIX --> SAVE
    SEE -- failed --> RR["automations.rerun_from"]
    SAVE -. later .-> DIS["automations.disable<br/>automations.remove"]
```

| Job | Methods |
|---|---|
| Build an editor or a node palette | `automations.schema`, `automations.nodes`, `automations.validate` |
| Build from words | `automations.draft`, then `automations.save` |
| Keep automations | `automations.save`, `automations.get`, `automations.list`, `automations.remove` |
| Turn triggers on and off | `automations.enable`, `automations.disable` |
| Run and test | `automations.run` (with `dry_run`, `trigger`, `mocks`), `tasks.get`, `tasks.cancel` |
| See what happened | `automations.runs`, `automations.run_get` |
| After a failure | `automations.fix`, `automations.rerun_from` |
| Explain to a person | `automations.explain` |

How to call CEP methods (envelope, tokens, tasks): [CEP reference](../../api/cep/README.md). Folder: `docs/automation/methods/`.
