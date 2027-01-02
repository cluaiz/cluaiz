---
method: "lock.status"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "lock"
summary: "Whether the caller has a PIN or pattern, and what they have locked with it; never the PIN"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "lock.status",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "app": false,
      "kind": "pin",
      "open_minutes": 15,
      "things": [
        {
          "open": false,
          "since": "2027-01-02T10:20:00.000Z",
          "thing": "chat:s_20270102_101500_k3p9"
        }
      ],
      "wait_seconds": 0
    }
  }
errors: []
---

# lock.status

Says whether the caller has a PIN or pattern, and lists what they have locked. The PIN itself is never in a reply: the Engine keeps only an Argon2id hash of it, in `config/locks.json` of its home.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `lock.status` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients: a person gives the PIN, no AI tool |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the locks of the caller
2. Say for each thing whether it is open for the caller now
3. Return the kind, the settings and the list

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the locks of the caller"]
    P0 --> P1["Say for each thing whether it is open for the caller now"]
    P1 --> P2["Return the kind, the settings and the list"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

No parameters.

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "lock.status",
  "params": {}
}
```

## Response and field meanings

| Field | Meaning |
|---|---|
| `kind` | `pin`, `pattern`, or null when there is none yet |
| `app` | Whether the App asks for it at its start. The Engine keeps the choice; the App covers its screen |
| `open_minutes` | Minutes without use until an open thing is locked again |
| `wait_seconds` | Above 0 after too many wrong tries: nothing is looked at for so long |
| `things` | What the caller has locked, since when, and whether it is open for them now |

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "kind": "pin",
    "app": false,
    "open_minutes": 15,
    "wait_seconds": 0,
    "things": [
      {
        "thing": "chat:s_20270102_101500_k3p9",
        "since": "2027-01-02T10:20:00.000Z",
        "open": false
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a value has the wrong form or a field is unknown | Fix the request against the Parameters table |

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
  "method": "lock.status",
  "params": {}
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
  "method": "lock.status",
  "params": {}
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

What other users have locked is not listed. A locked chat or project of somebody else is seen in `sessions.list` and `projects.list` with `locked` and `locked_by`.

- [`lock.set_up`](lock.set_up.md)
- [`lock.change`](lock.change.md)
- [`lock.settings`](lock.settings.md)
- [`lock.check`](lock.check.md)
- [`lock.add`](lock.add.md)
- [`lock.delete`](lock.delete.md)
- [`lock.open`](lock.open.md)
- [`lock.close`](lock.close.md)
- [`lock.turn_off`](lock.turn_off.md)

## Implementation reference

- [api/src/cep/methods/lock.rs](../../../../../api/src/cep/methods/lock.rs)
- [agents/src/memory/lock.rs](../../../../../agents/src/memory/lock.rs)
