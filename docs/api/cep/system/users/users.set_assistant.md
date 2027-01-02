---
method: "users.set_assistant"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "Keeps the settings of the caller's Assistant for all their devices; nobody else reads them"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "settings"
    type: "object"
    req: true
    desc: "Everything the App keeps for the Assistant, at most 64 KB of JSON; it takes the place of what was there"
    example: {"every":true,"words":"Short answers"}
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "users.set_assistant",
    "params": {
      "settings": {
        "every": true,
        "words": "Short answers"
      }
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "settings": {
        "every": true,
        "words": "Short answers"
      }
    }
  }
errors:
  - code: -32006
    type: "too_large"
    when: "The settings are over 64 KB (`data.limit` and `data.got` in bytes); nothing was changed"
---

# users.set_assistant

Keeps the settings of the caller's own Assistant, so they are the same on all their devices. The object is saved whole, in place of the one before: send all settings, not only the changed one.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `users.set_assistant` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: these are a user's own choices |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | Writes `assistant.json` of the caller |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse settings over 64 KB
2. Save the object in place of the one before
3. Return it

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse settings over 64 KB"]
    P0 --> P1["Save the object in place of the one before"]
    P1 --> P2["Return it"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `settings` | object | Yes | Everything the App keeps for the Assistant, at most 64 KB of JSON; it takes the place of what was there |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "users.set_assistant",
  "params": {
    "settings": {
      "every": true,
      "words": "Short answers"
    }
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
    "settings": {
      "every": true,
      "words": "Short answers"
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32006` / `too_large` | The settings are over 64 KB (`data.limit` and `data.got` in bytes); nothing was changed | Send shorter texts |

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
  "method": "users.set_assistant",
  "params": {
    "settings": {
      "every": true,
      "words": "Short answers"
    }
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
  "method": "users.set_assistant",
  "params": {
    "settings": {
      "every": true,
      "words": "Short answers"
    }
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

Kept in `memory/users/<id>/assistant.json`, and as the record `user_assistant` in a configured store. When two devices save at the same time, the later call stays. Put no password or key into it: it is not a store for secrets.

- [`users.assistant`](users.assistant.md)
- [`users.me`](users.me.md)
- [`users.update`](users.update.md)

## Implementation reference

- [api/src/cep/methods/profile.rs](../../../../../api/src/cep/methods/profile.rs)
- [agents/src/memory/directory_assistant.rs](../../../../../agents/src/memory/directory_assistant.rs)
