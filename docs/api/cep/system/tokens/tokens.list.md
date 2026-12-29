---
method: "tokens.list"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "The API keys (name, user, hint, created, expiry, last use, sources, scopes, groups, limits with remaining requests and reset time); never a key itself"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "tokens.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "api_auth_required": false,
      "key_storage": "hash",
      "tokens": [
        {
          "created_at": "2026-12-06T10:00:00+00:00",
          "expired": false,
          "expires_at": null,
          "groups": [],
          "hint": "sk-cluaiz-…9a1f",
          "last_used_at": null,
          "limits": [],
          "name": "ci-bot",
          "rate_limits": null,
          "scopes": [],
          "sources": "any",
          "stored": "hash",
          "user": "u_3f9ac01d5e7b2468"
        }
      ]
    }
  }
errors: []
---

# tokens.list

Lists the API keys. It never returns a key or its hash, whatever `auth.key_storage` is. Only the owner may call it.

Each entry has:

| Field | Meaning |
|---|---|
| `name` | The key's name |
| `user` | The user the key signs in; several keys may name one user |
| `hint` | The prefix and the last 4 characters, such as `sk-cluaiz-…9a1f` |
| `stored` | `plain` (can be shown with `tokens.show`) or `hash` (cannot be shown again) |
| `created_at`, `expires_at`, `expired` | RFC 3339 times; `expires_at` null means no expiry |
| `last_used_at` | The last request with this key, from `config/api_key_usage.json` (written at most once a minute), or null |
| `sources`, `scopes`, `groups` | Where the key may be used from and which CEP methods it may call; empty lists mean all |
| `rate_limits` | The key's own limits, or null for the global `auth.rate_limit` |
| `limits` | Each limit that applies now, with `max_requests`, `window_seconds`, `remaining` and `reset_at` (Unix seconds when the window ends). Empty while no limit applies |

The reply also has `api_auth_required` (the saved toggle) and `key_storage` (the setting).

Related: [`tokens.create`](tokens.create.md), [`tokens.show`](tokens.show.md), [`tokens.rotate`](tokens.rotate.md), [`tokens.revoke`](tokens.revoke.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `tokens.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the keys from `permission.json`
2. For each key return its name, hint, storage, created and expiry times, last use, sources, scopes, groups and limits with the requests left in each window
3. Return them with `api_auth_required` and `key_storage`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the keys from permission.json"]
    P0 --> P1["For each key return its name, hint, storage, created and expiry …"]
    P1 --> P2["Return them with api_auth_required and key_storage"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "tokens.list",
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
    "api_auth_required": false,
    "key_storage": "hash",
    "tokens": [
      {
        "created_at": "2026-12-06T10:00:00+00:00",
        "expired": false,
        "expires_at": null,
        "groups": [],
        "hint": "sk-cluaiz-…9a1f",
        "last_used_at": null,
        "limits": [],
        "name": "ci-bot",
        "rate_limits": null,
        "scopes": [],
        "sources": "any",
        "stored": "hash"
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
  "method": "tokens.list",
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
  "method": "tokens.list",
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

Owner only, not over MCP. A key itself is never returned, only its hint.

- [`tokens.create`](tokens.create.md)
- [`tokens.revoke`](tokens.revoke.md)
- [`tokens.rotate`](tokens.rotate.md)
- [`tokens.show`](tokens.show.md)

## Implementation reference

- [api/src/cep/methods/tokens.rs](../../../../../api/src/cep/methods/tokens.rs)
