---
method: "agents.run"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "Sends an agent a message: it answers in its own conversation, with its AGENT.md as the system prompt after the organisation's and the session's rules; the run is recorded in the session"
scope: "exec"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "max_tokens"
    type: "integer | null"
    req: false
    desc: "Most tokens of the answer"
    example: null
  - name: "message"
    type: "string"
    req: true
    desc: "What the agent is asked"
    example: "Which database for the reports?"
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher`"
    example: "raman"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the agent is in"
    example: "s1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.run",
    "params": {
      "message": "Which database for the reports?",
      "name": "raman",
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "answer": "Postgres: the reports need joins.",
      "model": "qwen3-4b-gguf-Q4_K_M",
      "name": "raman",
      "session_id": "s1/agents/raman",
      "usage": {
        "completion_tokens": 9,
        "prompt_tokens": 210
      }
    }
  }
errors:
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
---

# agents.run

Sends an agent a message. The agent answers in its own conversation: the system prompt is the organisation's rules, then the session's `AGENTS.md`, then the agent's `AGENT.md`; its earlier messages come from its own log. Its `model` is used when set. The parent session records `agent.asked` and `agent.answered` events with their authors, and one `agent_run` activity line (agent, model, time in ms) is written.

The organisation part comes from its configured primary. A failed primary read
stops the run before sending a prompt to the model; it does not silently omit
those instructions. The session's local `AGENTS.md` still follows it.

The model of a chat can do the same itself: when the request's `session_id` has agents, the chat offers the function `agent_run` (`name`, `message`) with each agent's name and description. Its question is written by `main` (or, inside an agent's own conversation, by that agent) with the model; a strict approval mode asks before the call. Agents nested more than four deep are not offered it.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `agents.run` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the agent name
2. Check that the caller may write to the session
3. Read the agent's AGENT.md and its own conversation so far
4. Build the system prompt: the organisation's and the session's rules, then the agent's instructions
5. Send one chat request in the agent's session with that system prompt, the conversation and `message`; the model is the agent's own, else the caller's
6. Record who asked and the answer in the parent session, write one `agent_run` activity line, and return the answer with its usage

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the agent name"]
    P0 --> P1["Check that the caller may write to the session"]
    P1 --> P2["Read the agent's AGENT.md and its own conversation so far"]
    P2 --> P3["Build the system prompt: the organisation's and the session's …"]
    P3 --> P4["Send one chat request in the agent's session with that system …"]
    P4 --> P5["Record who asked and the answer in the parent session, write one …"]
    P5 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `max_tokens` | integer \| null | No | Most tokens of the answer |
| `message` | string | Yes | What the agent is asked |
| `name` | string | Yes | The agent: its name, or `raman/researcher` |
| `session_id` | string | Yes | The session the agent is in |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.run",
  "params": {
    "message": "Which database for the reports?",
    "name": "raman",
    "session_id": "s1"
  }
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "answer": "Postgres: the reports need joins.",
    "model": "qwen3-4b-gguf-Q4_K_M",
    "name": "raman",
    "session_id": "s1/agents/raman",
    "usage": {
      "completion_tokens": 9,
      "prompt_tokens": 210
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `agent_not_found` | No such agent in the session | Check the id (list the items first); it may have been removed |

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

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.run",
  "params": {
    "message": "Which database for the reports?",
    "name": "raman",
    "session_id": "s1"
  }
}''')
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
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.run",
  "params": {
    "message": "Which database for the reports?",
    "name": "raman",
    "session_id": "s1"
  }
};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const reply = await response.json();
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

One answer per call, not streamed. With `tools: "none"` in its AGENT.md the agent gets no tools. Each run adds to the agent's conversation, so later runs see earlier ones.

- [`agents.delete`](agents.delete.md)
- [`agents.get`](agents.get.md)
- [`agents.list`](agents.list.md)
- [`agents.set`](agents.set.md)

## Implementation reference

- [api/src/cep/methods/agents.rs](../../../../../api/src/cep/methods/agents.rs)
