---
method: "work.status"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "work"
summary: "Read a background job: its status, its answer, or the reason it failed"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project of that chat, when it has one"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The chat the job belongs to"
    example: "chat"
  - name: "task_id"
    type: "string"
    req: true
    desc: "From `work.start`"
    example: "t_example"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "work.status",
    "params": {
      "session_id": "chat",
      "task_id": "t_example"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "result": {
        "answer": "Three points were open."
      },
      "status": "completed",
      "stop_confirmed": true,
      "task_id": "t_example"
    }
  }
errors:
  - code: -32004
    type: "task_not_found"
    when: "No such job of this chat, or it was kept for its hour"
---

# work.status

Reads a background job of a chat: whether it still runs, its answer, or the reason it failed.

Calls are described in the [voice overview](../../ai-inference/voice/README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `work.status` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the chat
2. Return the job when it belongs to this caller and chat

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the chat"]
    P0 --> P1["Return the job when it belongs to this caller and chat"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `project_id` | string \| null | No | The project of that chat, when it has one |
| `session_id` | string | Yes | The chat the job belongs to |
| `task_id` | string | Yes | From `work.start` |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "work.status",
  "params": {
    "session_id": "chat",
    "task_id": "t_example"
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "result": {
      "answer": "Three points were open."
    },
    "status": "completed",
    "stop_confirmed": true,
    "task_id": "t_example"
  }
}
```

| Field | Meaning |
|---|---|
| `task_id` | Send it to `work.status` and `work.cancel` |
| `status` | `working`, `completed`, `failed` or `cancelled` |
| `stop_confirmed` | Whether the model has stopped working on the job |
| `result.answer` | The agent's answer, once completed |
| `reason` | Why it failed, such as `busy`, `model_not_found` or `nothing_made` (it began to make an automation or an agent and made none) or `tool_not_used` (the work needs a tool and the agent used none) |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `work`, `chat`, `sessions` and `agents` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32004` / `task_not_found` | No such job of this chat, or it was kept for its hour | Start the job again; its answer is also in the chat log when it had finished |

Match on `error.code` and `error.data.type`, not on the message text.

## cURL

Save the request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

```python
import json, os, requests

payload = json.load(open("request.json", encoding="utf-8"))
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=60,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"]))
print(reply["result"])
```

## JavaScript / Node.js

Keep the token in a trusted client, never in a public web page.

```javascript
import { readFile } from "node:fs/promises";

const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: await readFile("request.json", "utf8"),
});
const reply = await response.json();
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

A job is kept for `voice.job_seconds` and a minute after it was started, and is forgotten at a restart of the Engine. `work.list` reads the jobs of a chat from its log, so it has them after a restart too.

- [`work.list`](work.list.md)
- [`work.start`](work.start.md)
- [`work.cancel`](work.cancel.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
