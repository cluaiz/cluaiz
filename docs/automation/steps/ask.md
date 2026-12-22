<!-- name: Step ask: one answer from a model
description: The ask step: an instruction and data go to a chat model and its answer is kept. -->

# `ask`: one answer from a model

Gives a model an instruction and data, and keeps its answer. Any chat model works: one installed in
Cluaiz, or a provider's (`<provider>/<model>`).

```yaml
- id: label
  ask: "Classify this issue."
  with: { title: "${{ trigger.body.issue.title }}", body: "${{ trigger.body.issue.body }}" }
  output_schema:
    type: object
    properties:
      kind: { enum: [bug, feature, question] }
      confidence: { type: number, minimum: 0, maximum: 1 }
    required: [kind]
```

```mermaid
flowchart TD
    I["instruction + with"] --> MSG["system: automation rules + system<br/>user: instruction, then the data as JSON"]
    MSG --> MOD{"model"}
    MOD --> LOC["installed model<br/>answer held to the schema"]
    MOD --> PRV["provider's model<br/>schema sent in the request"]
    LOC --> ANS["answer"]
    PRV --> ANS
    ANS --> HS{"output_schema?"}
    HS -- no --> TXT["output: the text"]
    HS -- yes --> OK{"valid JSON of that shape?"}
    OK -- yes --> JS["output: the JSON"]
    OK -- no --> RTY{"schema_retries left?"}
    RTY -- yes --> AGAIN["ask again, naming the problem"] --> ANS
    RTY -- no --> BAD["failed: invalid_output"]
```

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `ask` | string |, (required) | The instruction. References are allowed |
| `with` | any | - | The data the model works on |
| `model` | string | The default chat model | An installed model id, or `<provider>/<model>` |
| `system` | string | - | Extra system text, before the instruction |
| `output_schema` | JSON Schema | - | The answer must be JSON of this shape. See [JSON answers](#json-answers) |
| `tools` | list of tool names | `[]` | Tools the model may call while answering, up to 3 rounds (same names as [`tool`](tool.md)); for more rounds, use [`agent`](agent.md) |
| `attachments` | list | `[]` | Files, images or sounds for the model: paths, `http(s)` URLs, data URIs or [file references](../references.md#file-references). See [Attachments](#attachments) |
| `think` | `on`, `off`, `auto` | `auto` | Thinking, as in chat. The thinking is kept in the record, not in the output |
| `effort` | `low`, `medium`, `high` | - | Thinking effort, where the model supports it |
| `max_tokens` | integer | The model's | Most tokens in the answer |
| `temperature`, `top_p`, `seed` | number | settings.json | As in chat |
| `session` | string | - | A chat id: the model gets that chat's memory and notes, and the exchange is added to it. Any other text names a chat of this automation, made on the first run. Without it, every `ask` starts fresh. See [A chat](#a-chat-session) |
| `schema_retries` | integer | `1` | Times to ask again when the answer does not match `output_schema` |
| `allow_untrusted` | boolean | `false` | The owner read the `untrusted_with_tools` warning: the step runs without asking first. See [Outside content](#outside-content) |
| Common fields | | | See [Steps](README.md#fields-every-step-may-have) |

## What the model receives

1. A system message: Automation's step instructions ("You are one step of an automated automation;
   answer only what is asked"), then `system`.
2. A user message: the instruction, then the data:

   ```text
   <instruction>

   Data:
   {"title": "...", "body": "..."}
   ```

   `with` is sent as JSON exactly as resolved. A string `with` is sent as it is.
3. With `output_schema`, the request carries it as `response_format` (`json_schema`). On an
   installed model, the Engine also holds the answer to the schema while it is generated, so it is
   well-formed JSON. With `tools` the calls keep working and the schema is not held by a grammar, as in
   llama-server; `CLUAIZ_JSON_TOOLS_GRAMMAR=on` holds the answer to "a call or the schema's JSON" (run 80). A provider's model gets the schema in its request; whether it is followed
   depends on the provider, and the answer is checked either way.

## Output

| Case | `steps.<id>.output` |
| --- | --- |
| No `output_schema` | The answer's text, trimmed |
| With `output_schema` | The parsed JSON, checked against the schema |

`steps.<id>.tokens` is `{ prompt, completion }`. The record also keeps the model's name, the
thinking (if any) and the time to the first token.

## JSON answers

When the answer is not valid JSON, or does not match `output_schema`, Automation asks again (up to
`schema_retries` times) with the problem named ("`kind` must be one of bug, feature, question").
If it still does not match, the step fails with kind `invalid_output`, and `error.details` holds the
last answer and the problems.

Use small schemas with `enum`s and `required` fields: they are easier for models and for later
conditions.

## Tools inside `ask`

With `tools`, the model may call those tools while it answers; each call is run as the automation,
and tools that need approval ask for it. One `ask` allows up to 3 rounds of calls; then the model is
asked for its answer without tools. A dry run calls only tools that change nothing; any other call
gets the answer "not run" and is marked `dry_run` in the record, as a `tool` step is. For more rounds, use [`agent`](agent.md). Tools must also be in
`permissions.tools`. `output_schema` goes with every request.

The step's record keeps every round as an `agent` step's does: `detail.rounds` with each call's tool,
input, whether it worked and its time, and `steps.<id>.rounds` is the number of rounds.

## A chat (`session`)

Every chat of the Engine is a session, the same ones the App's chat lists. With `session`, the step
works in one of them, as a person in the App's chat would:

- The model gets the chat's messages, memory and notes, and the step's question and the answer are
  added to the chat.
- A chat id the automation's user may write to (a chat they made in the App, a project chat, a chat
  of the coding agent) is used as it is. Its title, project and other fields are not changed. It
  must be a plain chat (kind `chat`) of the automation's own project, or one of the user's personal
  chats for an automation outside a project. A chat of another project needs that project in
  `permissions.projects`. A run, an agent's session or an automation's own session is refused
  (`permission`), also when the id comes from an input or a webhook body.
- Any other text (`session: daily-notes`) names a chat of this automation. The first run makes it:
  a chat with an id from the Engine, the title `daily-notes`, linked to the automation (its `parent`
  is the automation's session, `app` is `{ "source": "automation", "automation": "<name>" }`), in
  the automation's project when the automation belongs to a registered project. Later runs continue
  that chat. If it was deleted, the next run makes a new one.
- A chat that has no messages yet starts with the step's system text. In a chat that already has
  messages, the step's `system` (when written) leads the step's message, so the chat's earlier
  messages stay as they are.
- `session` needs the scope `write` in `permissions.scopes`: the step adds to a chat. A chat the
  automation's user may only read fails the step with `permission`; one they may not open fails it
  with `not_found`.
- The chat keeps one exchange per step: the step's message and its final answer. With `tools`, each
  call and its result are kept as tool steps (as for a chat in which the Engine called tools). Tool
  rounds and schema retries are not chat messages, so a later run sends the chat again as any
  provider accepts it. A step that fails before its model answered is taken out of the chat, its
  message too, so the chat never holds an empty answer or two user messages in a row. A step whose
  model answered and then failed (an answer that does not match `output_schema`) keeps that answer.
- A dry run keeps nothing: the step answers as if it named no chat, and its record says so.

The record keeps the chat in `detail.chat`: `{ "session": "<id>", "new": true }`.

## Attachments

`attachments` go with the step's message as the content parts the App's chat sends: an image as
`image_url`, a sound as `audio_url`, a video as `video_url`, any other file (PDF, DOCX, text) as
`file_url`, each as a data URI. A document is read by the chat's own extraction, as a file attached
in the App is.

| Source | Read when |
| --- | --- |
| A path (`~` is the home folder; a relative path such as `./files/a.png` starts at the project's folder) | It is inside `permissions.folders`, or the folder of a granted tool. A [file reference](../references.md#file-references) to a file of this run is always read |
| An `http(s)` URL | Its host, and every host it redirects to, is in `permissions.network`, as for [`ingest`](call.md#what-can-be-called) |
| A `data:` URI | Always |

All of a step's attachments together stay under the media input limit (`media` in settings.json).

## Outside content

Text from webhooks, web pages, mails or files from others can carry instructions meant for the
model. When an `ask` step gets such data **and** can use tools that send data out **and** the automation
can read private data, `automations.validate` warns (`untrusted_with_tools`) and the step waits for
approval before it runs. See [Permissions and security](../permissions.md#outside-content-and-ai-steps).

## Errors

| Kind | When |
| --- | --- |
| `invalid_output` | The answer never matched `output_schema` |
| `provider` | A provider's model failed (key, rate limit, the provider's error) |
| `rate_limit` | The provider is limiting the key |
| `model` | An installed model could not load or generate (memory, missing file) |
| `limit` | The request does not fit the model's context, even after leaving old turns out |
| `permission` | The model, a tool, an attachment's folder or host, or the chat is not allowed |
| `not_found` | `session` names a chat the automation's user may not open, or an attachment cannot be read |
| `timeout` | Longer than `timeout` (default `10m`) |
