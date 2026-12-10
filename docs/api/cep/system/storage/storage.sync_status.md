---
method: "storage.sync_status"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Where each replica stands and what waits in each shared event and record outbox"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.sync_status",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "outboxes": {},
      "replicas": [
        {
          "events_behind": 0,
          "last_error": null,
          "last_synced": "2026-12-03T10:05:00.000Z",
          "name": "team-pg",
          "sessions_behind": 0
        }
      ]
    }
  }
errors: []
---

# storage.sync_status

Where each replica stands (last sync, last error, chats and events behind) and what waits in each outbox of a remote primary.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.sync_status` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Return each replica's last sync, last error and how far behind it is, and what waits in each outbox

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Return each replica's last sync, last error and how far behind it …"]
    P0 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.sync_status",
  "params": {}
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "outboxes": {},
    "replicas": [
      {
        "events_behind": 0,
        "last_error": null,
        "last_synced": "2026-12-03T10:05:00.000Z",
        "name": "team-pg",
        "sessions_behind": 0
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
  "method": "storage.sync_status",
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
  "method": "storage.sync_status",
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

Read only.

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.test_store`](storage.test_store.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
