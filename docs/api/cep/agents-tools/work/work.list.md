---
method: "work.list"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "work"
summary: "The background jobs of a chat, newest first: running ones with their step, ended ones with their result"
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
    desc: "The chat"
    example: "chat"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "work.list",
    "params": {
      "session_id": "chat"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "jobs": [
        {
          "agent": "job-1a2b3c4d",
          "agent_name": "Researcher",
          "approval": null,
          "created_at": "2026-12-23T10:00:00.000Z",
          "ended_at": null,
          "model": "assistant",
          "queued": false,
          "reason": null,
          "result": null,
          "session_id": "chat/agents/job-1a2b3c4d",
          "status": "working",
          "step": 2,
          "task_id": "t_example",
          "text": "price of rice",
          "title": "Prices",
          "with": "web-search"
        }
      ]
    }
  }
errors: []
---

# work.list

The background jobs of a chat, newest first: running ones with their last step and an approval they wait for, ended ones with their result or the reason they failed. It is complete after a reload of the client and after a restart of the Engine.

Calls are described in the [voice overview](../../ai-inference/voice/README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `work.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the chat
2. Read the jobs from the log of the chat, and take the running ones from memory

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the chat"]
    P0 --> P1["Read the jobs from the log of the chat, and take the running ones from memory"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `project_id` | string \| null | No | The project of that chat, when it has one |
| `session_id` | string | Yes | The chat |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "work.list",
  "params": {
    "session_id": "chat"
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "jobs": [
      {
        "agent": "job-1a2b3c4d",
        "agent_name": "Researcher",
        "approval": null,
        "created_at": "2026-12-23T10:00:00.000Z",
        "ended_at": null,
        "model": "assistant",
        "queued": false,
        "reason": null,
        "result": null,
        "session_id": "chat/agents/job-1a2b3c4d",
        "status": "working",
        "step": 2,
        "task_id": "t_example",
        "text": "price of rice",
        "title": "Prices",
        "with": "web-search"
      }
    ]
  }
}
```

| Field | Meaning |
|---|---|
| `task_id`, `title`, `model` | The job |
| `agent` | The ID of the agent; `work.start` with it goes on with its conversation |
| `agent_name` | Its readable name, unique in the chat |
| `session_id` | The session the job works in. `sessions.messages` reads it, also while the job runs |
| `status` | `working`, `input_required` (waits for an approval), `completed`, `failed` or `cancelled` |
| `queued` | Whether the job waits until its agent has done an earlier one. Its `status` is `working` then |
| `with` | What the work is done with, for a job that the voice of a call gave out: an installed tool, `writing`, `automations` or `agents`. Else null |
| `step` | How many steps with a tool it has begun |
| `text` | In short: the result, else the last step, else the task. Always there |
| `result` | The whole result of a completed job, else null |
| `reason` | Why it failed, else null. `engine_restarted`: the Engine ended while it worked |
| `approval` | `approval_id`, `tool`, `category`, `capabilities`, `parameters` and `timeout_seconds` of the approval it waits for, else null. Answer with `approvals.approve` or `approvals.reject` |
| `created_at`, `ended_at` | UTC times |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `work`, `chat`, `sessions` and `agents` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |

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

`rpc.discover` lists this method to callers who may use it. A result over 8 KB is kept beside the log and read back here.

- [`work.start`](work.start.md)
- [`work.status`](work.status.md)
- [`work.cancel`](work.cancel.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/board.rs](../../../../../api/src/voice/board.rs)
