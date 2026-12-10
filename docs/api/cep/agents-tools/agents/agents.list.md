---
method: "agents.list"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "The agents of a session (or of an agent, for its own agents)"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session (or an agent's session, for its own agents)"
    example: "s1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.list",
    "params": {
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "agents": [
        {
          "description": "CTO assistant",
          "instructions": "You are Raman, the CTO assistant. Answer short.",
          "model": "qwen3-4b-gguf-Q4_K_M",
          "name": "raman",
          "role": "cto",
          "session_id": "s1/agents/raman"
        }
      ]
    }
  }
errors: []
---

# agents.list

Lists the agents of a session. An agent's own session (`<session>/agents/<name>`) lists the agents inside that agent, so nested agents are read one level at a time.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `agents.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may open the session (owner, a shared member, or the organisation by its `share`)
2. Read the AGENT.md of every agent of the session (or of an agent, for its own agents)
3. Return each agent's fields and session id

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may open the session (owner, a shared …"]
    P0 --> P1["Read the AGENT.md of every agent of the session (or of an agent, …"]
    P1 --> P2["Return each agent's fields and session id"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string | Yes | The session (or an agent's session, for its own agents) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "agents.list",
  "params": {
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
    "agents": [
      {
        "description": "CTO assistant",
        "instructions": "You are Raman, the CTO assistant. Answer short.",
        "model": "qwen3-4b-gguf-Q4_K_M",
        "name": "raman",
        "role": "cto",
        "session_id": "s1/agents/raman"
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |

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
  "method": "agents.list",
  "params": {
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
  "method": "agents.list",
  "params": {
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

Read only. A session without agents returns an empty list.

- [`agents.delete`](agents.delete.md)
- [`agents.get`](agents.get.md)
- [`agents.run`](agents.run.md)
- [`agents.set`](agents.set.md)

## Implementation reference

- [api/src/cep/methods/agents.rs](../../../../../api/src/cep/methods/agents.rs)
