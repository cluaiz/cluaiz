<!-- name: Step call: an Engine method or route
description: The call step: runs one CEP method or Engine route in the same program, not over HTTP. -->

# `call`: run an Engine method or route

Runs one CEP method through the Engine's CEP dispatcher, or one of the Engine's routes (`ingest`,
`embeddings`, `speech`, `transcription`), in the same program (not over HTTP).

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
    K -- route --> RT["ingest, embeddings,<br/>speech, transcription"]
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

**The `embeddings`, `speech` and `transcription` routes** run the same code as
[`POST /v1/embeddings`](../../api/inference/embeddings.md), [`POST /v1/audio/speech`](../../api/inference/audio_speech.md) and
[`POST /v1/audio/transcriptions`](../../api/inference/audio_transcriptions.md), with that request as `with`, so an installed model or a provider's
model answers as it does for any caller. The automation's limits are on top:

| Route | `with` | What is checked |
| --- | --- | --- |
| `embeddings` | `input`: a text, a list of texts, or one image part with text parts; `model` | The model. An image `source` is read as an `ingest` source is |
| `speech` | `input` (the text), `voice`, `language`, `speed`; `model` | The model |
| `transcription` | `file` (or `input_source`), `language`, `prompt`; `model` | The model. The audio is read as an `ingest` source is |

A `model` must be in `permissions.models`; without one the route uses the default model of its kind,
which needs `*`. A local file is read by the step and sent as a data URI, so the route never opens a
path the automation may not read. A step takes one answer: `stream` is always off. Each route changes
nothing, so it needs the scope `read` and runs for real in a dry run.

For a chat answer, use [`ask`](ask.md) or [`agent`](agent.md), not a route.

**Not callable from an automation** (`not_callable`): `automations.*` methods that change automations (`automations.save`,
`automations.delete`, `automations.enable`, `automations.disable`), `automations.draft` and `automations.fix`, `tokens.*`, `invites.*`, `system.exec`, `config.set`, and
`approvals.approve` / `approvals.reject`. An automation does not change its own rules, mint tokens or run
programs; use a plugin for a program, through [`tool`](tool.md) or [`code`](code.md).

## Output

The method's `result`, or a route's JSON answer: for `ingest` `{ status, total_sources, processed_sources }`, for
`embeddings` `{ data: [{ embedding, index }], model, usage }`, for `speech` and `transcription`
`{ status, task, model, output }` with `output.audio_data` (a WAV data URI) or `output.text`.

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
