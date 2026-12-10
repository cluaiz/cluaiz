---
method: "storage.unset_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Removes a named session store from the settings (its data stays where it is)"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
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
    "method": "storage.unset_store",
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
      "removed": true
    }
  }
errors:
  - code: -32005
    type: "store_in_use"
    when: "A rule still names the store"
  - code: -32004
    type: "store_not_found"
    when: "No store with that name"
---

# storage.unset_store

Removes a named store from the settings. Its data stays where it is. Refused while a rule still names the store.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.unset_store` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Remove the store from the settings; refuse an unknown name
2. Refuse when a rule still names it (`store_in_use`)
3. Save the settings

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Remove the store from the settings; refuse an unknown name"]
    P0 --> P1["Refuse when a rule still names it (store_in_use)"]
    P1 --> P2["Save the settings"]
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
  "method": "storage.unset_store",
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
    "removed": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32005` / `store_in_use` | A rule still names the store | Read the current state, then decide; do not retry in a loop |
| `-32004` / `store_not_found` | No store with that name | Check the id (list the items first); it may have been removed |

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
  "method": "storage.unset_store",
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
  "method": "storage.unset_store",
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

Owner only. The store's data stays where it is.

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.test_store`](storage.test_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
