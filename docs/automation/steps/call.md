<!-- name: Step call: an Engine method or route
description: The call step: runs one CEP method or Engine route in the same program, not over HTTP. -->

# `call`: run an Engine method or route

Runs one CEP method through the Engine's CEP dispatcher, or the Engine's `ingest` route, in the same program (not over HTTP).

```yaml
- id: text
  call: ingest
  with: { source: "${{ trigger.path }}" }

- id: saved
  call: fs.write
  with: { path: "~/Notes/${{ trigger.name }}.md", text: "${{ steps.summary.output }}" }
```

```mermaid
flowchart LR
    C["call: name"] --> K{"a CEP method<br/>or an Engine route?"}
    K -- method --> M["CEP dispatcher, in-process"]
    K -- route --> RT["ingest"]
    M --> P{"method, scope, folders,<br/>hosts, model allowed?"}
    RT --> P
    P -- no --> NP["failed: permission"]
    P -- yes --> D{"deletes or overwrites?"}
    D -- yes --> AP["approval"] --> RUN
    D -- no --> RUN["run"]
    RUN --> TK{"runs as a task?"}
    TK -- yes --> WT["wait for its result"] --> OUT
    TK -- no --> OUT["output: the result"]
```

## Fields

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `call` | string | Yes | A CEP method name, or a route name from the table below |
| `with` | object | No | The method's `params`, or the route's request body |
| Common fields | | | See [Steps](README.md#fields-every-step-may-have) |

## What can be called

**CEP methods.** Any method in the [CEP reference](../../api/cep/README.md), with the same
parameters as there. A method that runs as a task (`audio.run`, `tools.install`, `models.download`)
is waited for; its task result is the output.

**The `ingest` route**: `call: ingest` with an [Ingest](../../api/inference/ingest.md) request as `with` gives the
route's JSON answer: the text of PDF, DOCX, DOC and text files, cut into `chunks`, and with a `model` their vectors
or a vision model's reading. It runs the same code as `POST /v1/ingest`, with the automation's limits on top:

| `source` | Read when |
| --- | --- |
| A path (a relative path starts in the workspace, `~` is the home folder) | It is inside `permissions.folders`, or the folder of a granted tool. A [file reference](../references.md#file-references) to a file of this run is always read |
| An `http(s)` URL | Its host, and every host it redirects to (5 redirects at most), is in `permissions.network`. A host only a pattern such as `*.example.com` matches must be on the public internet; to read from a local or private address, write that host itself |
| A `data:` URI | Always |

A `model` must be in `permissions.models`. Saving an automation asks for the paths, the hosts and the model written
in its `ingest` steps. A source that is missing, not allowed or cannot be downloaded fails the step, and so does every document failing to
read; when only some of the documents cannot be read, `status` is `partial` and each failed one has its `error`.

```yaml
- id: text
  call: ingest
  with: { source: ["~/Docs/handbook.pdf", "~/Docs/leave.docx"] }
- id: summary
  ask: "Summarise the leave rules."
  with: { document: "${{ steps.text.output.processed_sources[0].chunks }}" }
```

For a chat answer, use [`ask`](ask.md) or [`agent`](agent.md), not a route.

**Not callable from an automation** (`not_callable`): `automations.*` methods that change automations (`automations.save`,
`automations.delete`, `automations.enable`, `automations.disable`), `automations.draft` and `automations.fix`, `tokens.*`, `system.exec`, `config.set`, and
`approvals.approve` / `approvals.reject`. An automation does not change its own rules, mint tokens or run
programs; use a plugin for a program, through [`tool`](tool.md) or [`code`](code.md).

## Output

The method's `result`, or for `ingest` the route's JSON answer: `{ status, total_sources, processed_sources }`.

## Permissions

The method must be in `permissions.methods` (`fs.write`, or a group: `fs.*`). Paths in `with` must be
inside `permissions.folders`; `~` at the start of an `fs.*` path is the home folder. The method's own scope (`read`, `write`, `exec`, `admin`) must be one
the automation was granted when it was saved. `fs.delete` and overwriting with `fs.write` ask for approval
as they do for any caller.

## Errors

| Kind | When |
| --- | --- |
| `invalid_input` | `with` does not match the method's parameters (CEP `-32602`) |
| `not_found` | The method's target does not exist (CEP `-32004`) |
| `permission` | The method, a path or a scope is not allowed (CEP `-32002`) |
| `approval_rejected` | The method asked for approval (CEP `-32003`) and the person said no |
| `conflict` | CEP `-32005`, such as a download already running |
| `limit` | CEP `-32006`, too large |
| `unavailable` | CEP `-32010`: a backend is missing or failed |
| `timeout` | Longer than `timeout` |

`steps.<id>.error.details` keeps the CEP error's `data` (`type`, `needs`, `errors`…).
