---
method: "storage.set_rule"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Sets which stores keep sessions: the Engine default, one project's sessions or one session"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string | null"
    req: false
    desc: "The project or session id (not for `default`)"
    example: "c1"
  - name: "level"
    type: "string"
    req: true
    desc: "`default`, `project` or `session`"
    example: "session"
  - name: "rule"
    type: "any"
    req: false
    desc: "The rule; null removes a project or session rule (it then follows the next level)"
    example: {"never_remote":true}
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.set_rule",
    "params": {
      "id": "c1",
      "level": "session",
      "rule": {
        "never_remote": true
      }
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "c1",
      "level": "session",
      "resolved": {
        "assets": null,
        "primary": "files",
        "replicas": []
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Unknown level, missing id, or the rule names a store that does not exist"
---

# storage.set_rule

Sets which stores keep chats: the Engine default, the chats of one project, or one chat; the nearest rule wins. A rule names a `primary`, any number of `replicas`, an `assets` store for blobs, or `never_remote: true` (the chat stays on this machine: only files and SQLite). With a remote primary, `local_cache: true` keeps a local copy of a session while it is used and removes it after `cache_idle_seconds` (default 1800) without use, once the remote store has every event. A remote primary always gets a local outbox, so a network drop never blocks or loses a message. `rule: null` removes a project or chat rule.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.set_rule` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the storage settings
2. Set or clear the rule at its level: the Engine default, one project or one session (a session or project rule needs `id`)
3. Save the settings
4. Return the rule as it now resolves

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the storage settings"]
    P0 --> P1["Set or clear the rule at its level: the Engine default, one …"]
    P1 --> P2["Save the settings"]
    P2 --> P3["Return the rule as it now resolves"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `id` | string \| null | No | The project or session id (not for `default`) |
| `level` | string | Yes | `default`, `project` or `session` |
| `rule` | any | No | The rule; null removes a project or session rule (it then follows the next level) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.set_rule",
  "params": {
    "id": "c1",
    "level": "session",
    "rule": {
      "never_remote": true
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
    "id": "c1",
    "level": "session",
    "resolved": {
      "assets": null,
      "primary": "files",
      "replicas": []
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32602` / `invalid_params` | Unknown level, missing id, or the rule names a store that does not exist | Fix the value named in the message; the same request fails again |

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
  "method": "storage.set_rule",
  "params": {
    "id": "c1",
    "level": "session",
    "rule": {
      "never_remote": true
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
  "method": "storage.set_rule",
  "params": {
    "id": "c1",
    "level": "session",
    "rule": {
      "never_remote": true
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

Owner only. New writes follow the rule; sessions already stored stay where they are until copied (`storage.copy`).

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.test_store`](storage.test_store.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
