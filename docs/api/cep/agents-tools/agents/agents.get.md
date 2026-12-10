---
method: "agents.get"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "One agent of a session: its AGENT.md fields and system prompt"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher` for an agent inside another"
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
    "method": "agents.get",
    "params": {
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
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
---

# agents.get

Returns one agent of a session: the fields of its `AGENT.md` (name, description, role, model, tools, skills, agents) and its system prompt (`instructions`).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `agents.get` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the agent name
2. Check that the caller may open the session (owner, a shared member, or the organisation by its `share`)
3. Read the agent's AGENT.md
4. Return its fields, its system prompt and its own session id

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the agent name"]
    P0 --> P1["Check that the caller may open the session (owner, a shared …"]
    P1 --> P2["Read the agent's AGENT.md"]
    P2 --> P3["Return its fields, its system prompt and its own session id"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | The agent: its name, or `raman/researcher` for an agent inside another |
| `session_id` | string | Yes | The session the agent is in |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.get",
  "params": {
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
  "method": "agents.get",
  "params": {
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
  "method": "agents.get",
  "params": {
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

Read only. An agent inside another is named `outer/inner`.

- [`agents.delete`](agents.delete.md)
- [`agents.list`](agents.list.md)
- [`agents.run`](agents.run.md)
- [`agents.set`](agents.set.md)

## Implementation reference

- [api/src/cep/methods/agents.rs](../../../../../api/src/cep/methods/agents.rs)
