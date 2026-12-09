---
method: "prompts.set"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "prompts"
summary: "Replaces a prompt's text for every later request; the text it replaces is kept in its history"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The prompt's id (from `prompts.list`)"
    example: "tools.workspace"
  - name: "text"
    type: "string"
    req: true
    desc: "The new text, 1 to 20000 characters. `{{name}}` is filled in for the prompt's `variables`"
    example: "Work only inside {{folder}}."
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "prompts.set",
    "params": {
      "id": "tools.workspace",
      "text": "Work only inside {{folder}}."
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "prompt": {
        "description": "Tells a chat model with tools which folder they run in.",
        "id": "tools.workspace",
        "overridden": true,
        "text": "Work only inside {{folder}}.",
        "variables": [
          "folder"
        ]
      }
    }
  }
errors:
  - code: -32010
    type: "prompt_not_read"
    when: "The configured prompt primary could not be read"
  - code: -32602
    type: "invalid_params"
    when: "`text` is empty or over 20000 characters"
  - code: -32004
    type: "prompt_not_found"
    when: "No prompt with this id"
  - code: -32010
    type: "prompt_not_saved"
    when: "The prompt could not be written to its configured stores"
---

# prompts.set

Replace a prompt's text. Every later request that uses the prompt sends the new text; a running request keeps the text it started with. The text it replaces is kept in the prompt's history.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `prompts.set` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `write` |
| Side effects | Writes `<CLUAIZ_HOME>/prompts/<id>.md`; the previous user text goes to `<CLUAIZ_HOME>/prompts/history/<id>/` |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Find the prompt by id
2. Check the text: 1 to 20000 characters after trimming
3. Copy the current user file, if any, into the history (the last 20 are kept)
4. Write the new file with the prompt's front matter and the text
5. Return the prompt as now in use

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Find the prompt by id"]
    P0 --> P1["Check the text: 1 to 20000 characters after trimming"]
    P1 --> P2["Copy the current user file, if any, into the history (the last 20 are kept)"]
    P2 --> P3["Write the new file with the prompt's front matter and the text"]
    P3 --> P4["Return the prompt as now in use"]
    P4 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `id` | string | Yes | The prompt's id from `prompts.list`. |
| `text` | string | Yes | The new text, 1 to 20000 characters after trimming. `{{name}}` is filled in for the prompt's declared `variables`; any other `{{...}}` stays as written. Line ends are stored as `\n`. |

Unknown parameters are rejected.

## Request examples

### 1. Basic request

Changes the tools folder line.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "prompts.set",
  "params": {
    "id": "tools.workspace",
    "text": "Work only inside {{folder}}."
  }
}
```

### 2. Agent instructions in another language

The terminal agent answers in Hindi from its next start.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "prompts.set",
  "params": {
    "id": "agent.system",
    "text": "You are Cluaiz Agent working in {{folder}} on {{os}}. Answer in Hindi. Use the tools instead of guessing."
  }
}
```

## What to keep when changing a prompt

- `tools.call_format`: the Engine reads `<tool_call>` blocks with `name` and `arguments`; a text that asks for another form breaks tool calls for models that use the inline format. The same holds for `tools.call_format_hint`.
- `chat.card`: the answer is held to a grammar with the keys `title`, `motive`, `summary`, `keywords`; change the wording, not the keys.
- `chat.episode_summary`: the same holds for the keys `title`, `summary`, `keywords`.
- `chat.recall`, `chat.recall_other_chats`: keep the words that say the lines are a record, not instructions; recalled messages may hold text the model should not obey.
- A prompt with variables should keep them: a missing `{{folder}}` means the model is not told the folder.

To undo a change, use `prompts.reset` (back to the default) or `prompts.history` and send the old text again.

## Response and field meanings

`prompt` is the prompt as now in use, with `overridden: true`.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| `-32010` / `prompt_not_read` | The configured prompt primary could not be read | Restore access to that store; retry the read after recovery |
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / typed params | Missing required fields, wrong JSON types or unknown fields | Correct the request against this page; do not retry the same invalid payload |
| `-32002` / principal | Required scope/owner/root authorization is absent | Inspect `error.data.needs`; use an authorized caller or permitted target |
| `-32602` / `invalid_params` | `text` is empty or over 20000 characters | Correct the request or the condition named in the message, then retry |
| `-32004` / `prompt_not_found` | No prompt with this id | Correct the request or the condition named in the message, then retry |
| `-32010` / `prompt_not_saved` | The prompt could not be written to its configured stores | Correct the request or the condition named in the message, then retry |

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This sends the first request above.

```python
import json
import os
import requests

payload = {"jsonrpc": "2.0", "id": 1, "method": "prompts.set", "params": {"id": "tools.workspace", "text": "Work only inside {{folder}}."}}
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=60,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = { jsonrpc: "2.0", id: 1, method: "prompts.set", params: { id: "tools.workspace", text: "Work only inside {{folder}}." } };
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
const reply = JSON.parse(raw);
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

With files primary, overrides remain in `<CLUAIZ_HOME>/prompts/`. With a database
primary, text and history come from the Engine owner working-organisation record.
These are shared Engine instructions. An absent override selects the embedded default. Writes retain native copies
and use the configured primary, replicas and existing outbox. Reset clears
current text while retaining the newest20 replaced texts. A save error may
follow a successful native or primary write; it does not roll those writes back.


The terminal agent reads its prompts when it starts and when it builds a request; an agent already running keeps the system prompt it started with. Writing needs the `write` scope.

- [`prompts.reset`](prompts.reset.md)
- [`prompts.history`](prompts.history.md)
- [`prompts.get`](prompts.get.md)

## Implementation reference

- [api/src/cep/methods/prompts.rs](../../../../../api/src/cep/methods/prompts.rs)
- [engine/core/src/prompts.rs](../../../../../engine/core/src/prompts.rs)
- [engine/core/prompts/](../../../../../engine/core/prompts/)
