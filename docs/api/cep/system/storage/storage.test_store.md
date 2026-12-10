---
method: "storage.test_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Connects to a named store and does one read"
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
    desc: "The store's name"
    example: "team-pg"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.test_store",
    "params": {
      "name": "team-pg"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "name": "team-pg",
      "ok": true
    }
  }
errors:
  - code: -32010
    type: "session_store_unavailable"
    when: "The store could not be reached"
---

# storage.test_store

Connects to a named store and does one read (an object store: one small write and read).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.test_store` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the named store in the settings (`store_not_found` otherwise)
2. Connect and do one read (an object store: one small write and read)
3. Return `ok`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the named store in the settings (store_not_found otherwise)"]
    P0 --> P1["Connect and do one read (an object store: one small write and read)"]
    P1 --> P2["Return ok"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | The store's name |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.test_store",
  "params": {
    "name": "team-pg"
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
    "name": "team-pg",
    "ok": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32010` / `session_store_unavailable` | The store could not be reached | Check that the store or model is reachable, then retry |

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
  "method": "storage.test_store",
  "params": {
    "name": "team-pg"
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
  "method": "storage.test_store",
  "params": {
    "name": "team-pg"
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

Nothing is saved or changed except the small check object in an object store.

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
