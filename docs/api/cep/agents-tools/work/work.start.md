---
method: "work.start"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "work"
summary: "Give work to an agent of the chat, which does it in the background with the tools of the chat"
scope: "exec"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "agent"
    type: "string | null"
    req: false
    desc: "The ID of an agent of this chat (`agents.set`, or `agent` of an earlier job), which goes on with its conversation"
    example: null
  - name: "agent_name"
    type: "string | null"
    req: false
    desc: "Instead of `agent`: a readable name for its role, up to 60 characters. The same name again is the same agent; while that one works, a second one gets the next number. Without both, a new agent has the title as its name"
    example: "Researcher"
  - name: "approval_mode"
    type: "string | null"
    req: false
    desc: "`full_access`, `sandboxed` or `strict`. Without it: that of your open call, or the Engine's own"
    example: null
  - name: "message"
    type: "string"
    req: true
    desc: "What is to be done, up to 32768 bytes"
    example: "Compare the prices of three suppliers"
  - name: "model"
    type: "string | null"
    req: false
    desc: "The chat model. Without it: the agent's own, that of your open call on this chat, or the Engine's"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project of that chat, when it has one"
    example: null
  - name: "request_id"
    type: "string"
    req: true
    desc: "A new ID for each job. The same request again returns the first job"
    example: "first"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The chat the job belongs to"
    example: "chat"
  - name: "title"
    type: "string | null"
    req: false
    desc: "A name for the job, up to 200 characters. Without it: the beginning of the message"
    example: "Prices"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "work.start",
    "params": {
      "agent_name": "Researcher",
      "message": "Compare the prices of three suppliers",
      "request_id": "first",
      "session_id": "chat",
      "title": "Prices"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "agent": "job-1a2b3c4d",
      "agent_name": "Researcher",
      "session_id": "chat/agents/job-1a2b3c4d",
      "status": "working",
      "stop_confirmed": false,
      "task_id": "t_example",
      "title": "Prices"
    }
  }
errors:
  - code: -32005
    type: "job_limit"
    when: "The user has `voice.max_jobs_per_user` running jobs"
  - code: -32005
    type: "agent_busy"
    when: "The agent works on another job"
  - code: -32005
    type: "needs_2_slots"
    when: "`serving.slots` is 1: a job with an installed model would hold the only slot"
  - code: -32005
    type: "slots_busy"
    when: "Jobs with an installed model use every slot but the one kept for calls (`data.running`, `data.slots`)"
  - code: -32005
    type: "other_model"
    when: "An open call or a running job uses another installed model"
  - code: -32005
    type: "model_required"
    when: "No model was named and none is chosen"
  - code: -32005
    type: "work_limit"
    when: "Every remembered request of the user belongs to a running job"
  - code: -32005
    type: "request_conflict"
    when: "This `request_id` was used with other parameters"
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
  - code: -32004
    type: "model_not_found"
    when: "The model is not installed"
---

# work.start

Gives a task to an agent of the chat, which works in the background while the user goes on talking or typing. The agent has the tools, the project and the approval mode of the chat, and a session of its own. When it ends, its result is told in the open call of the user, or written into the chat. The voice of a call starts jobs in the same way.

Calls are described in the [voice overview](../../ai-inference/voice/README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `work.start` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Starts a turn in the agent's session, which may use tools. A new name makes an agent `job-…` in the chat |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the chat and that an API key reaches `chat`, `sessions` and `agents`
2. Return the first job when the request is a repeat
3. Choose the model: `model`, the agent's own, that of the user's open call on this chat, or the chat model of the Engine
4. Check the running jobs of the user and, for an installed model, the slots: one is always left for a call, and every job and call uses the same installed model. A provider's model uses no slot
5. Start the job, make its worker and return its ID. The job goes on when the call ends

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the chat and that an API key reaches chat, sessions and agents"]
    P0 --> P1["Return the first job when the request is a repeat"]
    P1 --> P2["Choose the model: model, the agent's own, that of the user's open call on this chat, or the chat model of the Engine"]
    P2 --> P3["Check the running jobs of the user and, for an installed model, the slots: one is always left for a call, and every job and call uses the same installed model. A provider's model uses no slot"]
    P3 --> P4["Start the job, make its worker and return its ID. The job goes on when the call ends"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `agent` | string \| null | No | The ID of an agent of this chat (`agents.set`, or `agent` of an earlier job), which goes on with its conversation |
| `agent_name` | string \| null | No | Instead of `agent`: a readable name for its role, up to 60 characters. The same name again is the same agent; while that one works, a second one gets the next number (`Researcher 2`). In a chat of several members the agent of another member is never used. Without both, a new agent has the title as its name |
| `approval_mode` | string \| null | No | `full_access`, `sandboxed` or `strict`. Without it: that of your open call, or the Engine's own. It can make the Engine's mode stricter, never looser |
| `message` | string | Yes | What is to be done, up to 32768 bytes |
| `model` | string \| null | No | The chat model, installed or `<provider>/<model>`. Without it: the agent's own, that of your open call on this chat, or the Engine's |
| `project_id` | string \| null | No | The project of that chat, when it has one |
| `request_id` | string | Yes | A new ID for each job. The same request again returns the first job |
| `session_id` | string | Yes | The chat the job belongs to |
| `title` | string \| null | No | A name for the job, up to 200 characters. Without it: the beginning of the message |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "work.start",
  "params": {
    "agent_name": "Researcher",
    "message": "Compare the prices of three suppliers",
    "request_id": "first",
    "session_id": "chat",
    "title": "Prices"
  }
}
```

To go on with the agent of an earlier job, send its `agent`, or the same `agent_name`. An agent does one job at a time.

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "agent": "job-1a2b3c4d",
    "agent_name": "Researcher",
    "session_id": "chat/agents/job-1a2b3c4d",
    "status": "working",
    "stop_confirmed": false,
    "task_id": "t_example",
    "title": "Prices"
  }
}
```

| Field | Meaning |
|---|---|
| `task_id` | Send it to `work.status` and `work.cancel` |
| `status` | `working`, `completed`, `failed` or `cancelled` |
| `stop_confirmed` | Whether the model has stopped working on the job |
| `session_id` | The session the job works in. `sessions.messages` reads it, also while the job runs |
| `title` | The name of the job |
| `agent`, `agent_name` | The ID and the readable name of the agent that does it |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `work`, `chat`, `sessions` and `agents` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32005` / `job_limit` | The user has `voice.max_jobs_per_user` running jobs (`data.running`, `data.limit`) | Wait until a job ends, or raise the setting |
| `-32005` / `agent_busy` | The agent works on another job | Wait for it, or start the job without `agent` |
| `-32005` / `needs_2_slots` | `serving.slots` is 1: a job with an installed model would hold the only slot | Set `serving.slots` to 2 or more when the machine has room for it, or use a provider's model |
| `-32005` / `slots_busy` | Jobs with an installed model use every slot but the one kept for calls (`data.running`, `data.slots`) | Wait until a job ends; `data.running` and `data.slots` tell how many there are |
| `-32005` / `other_model` | An open call or a running job uses another installed model | Send the model of the call, or wait until it ends |
| `-32005` / `model_required` | No model was named and none is chosen | Send `model`, or choose a chat model |
| `-32005` / `work_limit` | Every remembered request of the user belongs to a running job | Wait until a job ends |
| `-32005` / `request_conflict` | This `request_id` was used with other parameters | Use a new `request_id` |
| `-32004` / `agent_not_found` | No such agent in the session | Read the agents of the session with `agents.list` |
| `-32004` / `model_not_found` | The model is not installed | Install the model or choose one from `models.list` |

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

One user has at most `voice.max_jobs_per_user` running jobs (4). With an installed model and `serving.slots` = N, N - 1 jobs run at once in the Engine. A job takes at most `voice.job_seconds` (3600). A step that needs an approval waits for it in `approvals.list`, as in a chat; an open call gets `job.approval`. The last requests of a user are remembered (`voice.remembered_jobs_per_user`) for `voice.remember_jobs_seconds`; jobs that ended make room for new ones.

- [`work.list`](work.list.md)
- [`work.status`](work.status.md)
- [`work.cancel`](work.cancel.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
