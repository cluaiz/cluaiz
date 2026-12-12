---
method: "storage.set_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Adds or changes a named session store; it is connected once before it is saved"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "connect_timeout_seconds"
    type: "integer | null"
    req: false
    desc: "Seconds a call waits to reach a remote database before it fails (default 3)"
    example: null
  - name: "database"
    type: "string | null"
    req: false
    desc: "Database name (document stores; default `cluaiz`)"
    example: null
  - name: "down_for_seconds"
    type: "integer | null"
    req: false
    desc: "Seconds calls fail at once after a failed call, while the outbox retries (default 15)"
    example: null
  - name: "kind"
    type: "string"
    req: true
    desc: "`files`, `sql`, `document`, `objects` or `plugin`"
    example: "sql"
  - name: "name"
    type: "string"
    req: true
    desc: "The store's name: 1 to 64 letters, digits, - or _ (`files` is the built-in store)"
    example: "local-db"
  - name: "options"
    type: "object"
    req: false
    desc: "Object store options (keys, region, endpoint)"
    example: null
  - name: "token"
    type: "string | null"
    req: false
    desc: "Bearer token (plugin stores)"
    example: null
  - name: "url"
    type: "string | null"
    req: false
    desc: "Connection URL: `sqlite:C:/data/sessions.db`, `postgres://…`, `mysql://…`, `mongodb://…`, `s3://bucket/prefix`, `http://…` (plugin)"
    example: "sqlite:C:/Users/me/sessions.db"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.set_store",
    "params": {
      "kind": "sql",
      "name": "local-db",
      "url": "sqlite:C:/Users/me/sessions.db"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "name": "local-db",
      "saved": true
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Bad name, kind or URL"
  - code: -32010
    type: "session_store_unavailable"
    when: "The store could not be reached with these details"
---

# storage.set_store

Adds or changes a named chat store: `sql` (a `sqlite:`, `postgres://` or `mysql://` URL), `document` (`mongodb://`), `objects` (blobs only: `s3://`, `gs://`, `az://`, `file://`, with `options`), `plugin` (a JSON-RPC store over `http(s)://`, with `token`) or another `files` folder. The store is connected once before it is saved. A `****` sent back in place of a secret keeps the stored secret.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.set_store` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the storage settings; a masked secret sent back keeps the saved one
2. Check the store's details
3. Connect to the store and do one read (an object store: one small write and read)
4. Save it and return `saved`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the storage settings; a masked secret sent back keeps the …"]
    P0 --> P1["Check the store's details"]
    P1 --> P2["Connect to the store and do one read (an object store: one small …"]
    P2 --> P3["Save it and return saved"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `connect_timeout_seconds` | integer \| null | No | Seconds a call waits to reach a remote database before it fails (default 3) |
| `database` | string \| null | No | Database name (document stores; default `cluaiz`) |
| `down_for_seconds` | integer \| null | No | Seconds calls fail at once after a failed call, while the outbox retries (default 15) |
| `kind` | string | Yes | `files`, `sql`, `document`, `objects` or `plugin` |
| `name` | string | Yes | The store's name: 1 to 64 letters, digits, - or _ (`files` is the built-in store) |
| `options` | object | No | Object store options (keys, region, endpoint) |
| `token` | string \| null | No | Bearer token (plugin stores) |
| `url` | string \| null | No | Connection URL: `sqlite:C:/data/sessions.db`, `postgres://…`, `mysql://…`, `mongodb://…`, `s3://bucket/prefix`, `http://…` (plugin) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.set_store",
  "params": {
    "kind": "sql",
    "name": "local-db",
    "url": "sqlite:C:/Users/me/sessions.db"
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
    "name": "local-db",
    "saved": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32602` / `invalid_params` | Bad name, kind or URL | Fix the value named in the message; the same request fails again |
| `-32010` / `session_store_unavailable` | The store could not be reached with these details | Check that the store or model is reachable, then retry |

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
  "method": "storage.set_store",
  "params": {
    "kind": "sql",
    "name": "local-db",
    "url": "sqlite:C:/Users/me/sessions.db"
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
  "method": "storage.set_store",
  "params": {
    "kind": "sql",
    "name": "local-db",
    "url": "sqlite:C:/Users/me/sessions.db"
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

Owner only. A store that cannot be reached is not saved.

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.test_store`](storage.test_store.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
