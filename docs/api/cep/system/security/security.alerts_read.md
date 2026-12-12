---
method: "security.alerts_read"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Marks security alerts read (all when `ids` is empty)"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "ids"
    type: "integer[]"
    req: false
    desc: "Alert ids; empty or absent: every alert"
    example: [3]
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.alerts_read",
    "params": {
      "ids": [
        3
      ]
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "marked": 1
    }
  }
errors: []
---

# security.alerts_read

Marks security alerts read. Send `ids` to mark those alerts; send no ids (or an empty list) to mark every alert. The reply says how many changed. Reading does not delete an alert: the file keeps the newest 500.

Related: [`security.alerts`](security.alerts.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `security.alerts_read` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Mark the alerts with these ids read, or all when `ids` is empty
2. Return how many were marked

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Mark the alerts with these ids read, or all when ids is empty"]
    P0 --> P1["Return how many were marked"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `ids` | integer[] | No | Alert ids; empty or absent: every alert |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "security.alerts_read",
  "params": {
    "ids": [
      3
    ]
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
    "marked": 1
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |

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
  "method": "security.alerts_read",
  "params": {
    "ids": [
      3
    ]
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
  "method": "security.alerts_read",
  "params": {
    "ids": [
      3
    ]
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

Owner only, not offered through MCP. Marking again changes nothing.

- [`security.access`](security.access.md)
- [`security.alerts`](security.alerts.md)
- [`security.summary`](security.summary.md)

## Implementation reference

- [api/src/cep/methods/security.rs](../../../../../api/src/cep/methods/security.rs)
