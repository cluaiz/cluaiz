---
method: "agents.set"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "Makes an agent in a session, or changes the fields sent; its conversation is a session inside the session"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "agents"
    type: "array | null"
    req: false
    desc: "Agents of the same session it may call"
    example: null
  - name: "description"
    type: "string | null"
    req: false
    desc: "What it does, in one line (the main agent reads it to pick an agent)"
    example: "CTO assistant"
  - name: "instructions"
    type: "string | null"
    req: false
    desc: "The system prompt (\"You are Raman, the CTO assistant …\")"
    example: "You are Raman, the CTO assistant. Answer short."
  - name: "model"
    type: "string | null"
    req: false
    desc: "Installed model id or `<provider>/<model>`; empty: the model of the request that runs it"
    example: null
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher` for an agent inside another (made when new)"
    example: "raman"
  - name: "role"
    type: "string | null"
    req: false
    desc: "A short job label kept in the agent's AGENT.md (`cto`); empty removes it"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the agent is in"
    example: "s1"
  - name: "skills"
    type: "array | null"
    req: false
    desc: "Skill names kept in the agent's AGENT.md and returned by `agents.get`"
    example: null
  - name: "tools"
    type: "any"
    req: false
    desc: "`\"all\"` (default), `\"none\"`, or a list of tool ids"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.set",
    "params": {
      "description": "CTO assistant",
      "instructions": "You are Raman, the CTO assistant. Answer short.",
      "name": "raman",
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "description": "CTO assistant",
      "instructions": "You are Raman, the CTO assistant. Answer short.",
      "model": "qwen3-4b-gguf-Q4_K_M",
      "name": "raman",
      "role": "cto",
      "session_id": "s1/agents/raman"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The name is not valid, or a new agent has no instructions"
  - code: -32004
    type: "session_not_found"
    when: "No session with this id: make one with sessions.create"
---

# agents.set

Makes an agent in a session, or changes the fields sent. The agent is a folder in the session, `agents/<name>/`, with its `AGENT.md` and its own conversation (a session of kind `agent`, owned like its parent). `name: "raman/researcher"` makes an agent inside `raman`. Agents exist only inside sessions.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `agents.set` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the agent name
2. Check that the caller may write to the session
3. For `outer/inner`, require that `outer` exists
4. Start from the agent's current fields (or a new agent) and change only the fields sent
5. Refuse an agent without `instructions`
6. Save its AGENT.md and give its own session the parent session's owner, organisation and sharing
7. Return the agent's fields

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the agent name"]
    P0 --> P1["Check that the caller may write to the session"]
    P1 --> P2["For outer/inner, require that outer exists"]
    P2 --> P3["Start from the agent's current fields (or a new agent) and change …"]
    P3 --> P4["Refuse an agent without instructions"]
    P4 --> P5["Save its AGENT.md and give its own session the parent session's …"]
    P5 --> P6["Return the agent's fields"]
    P6 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `agents` | array \| null | No | Agents of the same session it may call |
| `description` | string \| null | No | What it does, in one line (the main agent reads it to pick an agent) |
| `instructions` | string \| null | No | The system prompt ("You are Raman, the CTO assistant …") |
| `model` | string \| null | No | Installed model id or `<provider>/<model>`; empty: the model of the request that runs it |
| `name` | string | Yes | The agent: its name, or `raman/researcher` for an agent inside another (made when new) |
| `role` | string \| null | No | A short job label kept in the agent's AGENT.md (`cto`); empty removes it |
| `session_id` | string | Yes | The session the agent is in |
| `skills` | array \| null | No | Skill names kept in the agent's AGENT.md and returned by `agents.get` |
| `tools` | any | No | `"all"` (default), `"none"`, or a list of tool ids |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.set",
  "params": {
    "description": "CTO assistant",
    "instructions": "You are Raman, the CTO assistant. Answer short.",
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
    "description": "CTO assistant",
    "instructions": "You are Raman, the CTO assistant. Answer short.",
    "model": "qwen3-4b-gguf-Q4_K_M",
    "name": "raman",
    "role": "cto",
    "session_id": "s1/agents/raman"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | The name is not valid, or a new agent has no instructions | Fix the value named in the message; the same request fails again |
| `-32004` / `session_not_found` | No session with this id: make one with sessions.create | Check the id (list the items first); it may have been removed |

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
  "method": "agents.set",
  "params": {
    "description": "CTO assistant",
    "instructions": "You are Raman, the CTO assistant. Answer short.",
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
  "method": "agents.set",
  "params": {
    "description": "CTO assistant",
    "instructions": "You are Raman, the CTO assistant. Answer short.",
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

Fields left out keep their value. An empty `model` or `role` removes it.

- [`agents.delete`](agents.delete.md)
- [`agents.get`](agents.get.md)
- [`agents.list`](agents.list.md)
- [`agents.run`](agents.run.md)

## Implementation reference

- [api/src/cep/methods/agents.rs](../../../../../api/src/cep/methods/agents.rs)
