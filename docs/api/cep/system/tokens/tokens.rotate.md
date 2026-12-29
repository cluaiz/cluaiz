---
method: "tokens.rotate"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "Replaces a key with a new one under the same name and rules; the old key stops working at once. The new key is in this reply"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "expires_at"
    type: "string | null"
    req: false
    desc: "Or a custom expiry: RFC 3339, or a date YYYY-MM-DD (the end of that day, UTC); must be in the future. Not together with `expires_in_days`"
    example: null
  - name: "expires_in_days"
    type: "integer | null"
    req: false
    desc: "A new expiry; default: the same lifetime as before, counted from now"
    example: null
  - name: "index"
    type: "integer | null"
    req: false
    desc: "Or its position in `tokens.list`, from 1"
    example: null
  - name: "token"
    type: "string | null"
    req: false
    desc: "The key's name, or its hint"
    example: "ci-bot"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "tokens.rotate",
    "params": {
      "token": "ci-bot"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "api_auth_required": false,
      "key_storage": "hash",
      "name": "ci-bot",
      "token": "sk-cluaiz-77e2…",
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
errors:
  - code: -32602
    type: "invalid_params"
    when: "Neither `token` nor `index` was sent, or the expiry is not valid"
  - code: -32004
    type: "token_not_found"
    when: "No key matches"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# tokens.rotate

Replaces an API key with a new one. The name, `sources`, `scopes`, `groups` and `rate_limits` stay; the old key stops working at once. The new key is in this reply. With `auth.key_storage` = `hash` it is never shown again, so copy it now. This is how a lost key is replaced, the way GitHub, Stripe and OpenAI do it.

## How it works

1. Find the key by `token` (name or hint) or `index`.
2. Make a new `sk-cluaiz-` key and store it as `auth.key_storage` says.
3. Expiry: `expires_in_days` (7, 30 or 90) or `expires_at` when sent. Otherwise the key keeps the same lifetime as before, counted from now (a 30-day key gets 30 days again). A key without expiry stays without expiry.
4. Save `permission.json`, update the running server and return the new key with the key list.

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> F{"Key found by token or index?"}
    F -- "no" --> N["token_not_found"]
    F -- "yes" --> E{"Expiry sent?"}
    E -- "no" --> S["Same lifetime as before, from now"]
    E -- "valid" --> G["The expiry that was sent"]
    E -- "not valid, or both fields" --> I["invalid_params: the old key stays"]
    S --> W["Store a new key with the old name and rules"]
    G --> W
    W --> P{"permission.json written?"}
    P -- "no" --> X["settings_not_saved: the old key stays"]
    P -- "yes" --> R["New key and key list; the old key no longer works"]
```

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | No target, or the expiry is not valid | Fix the request |
| `-32004` / `token_not_found` | No key matches | Read `tokens.list` |
| `-32010` / `settings_not_saved` | permission.json could not be written | The old key is unchanged; fix the file system problem and retry |

Related: [`tokens.create`](tokens.create.md), [`tokens.revoke`](tokens.revoke.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `tokens.rotate` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `expires_at` | string \| null | No | Or a custom expiry: RFC 3339, or a date YYYY-MM-DD (the end of that day, UTC); must be in the future. Not together with `expires_in_days` |
| `expires_in_days` | integer \| null | No | A new expiry; default: the same lifetime as before, counted from now |
| `index` | integer \| null | No | Or its position in `tokens.list`, from 1 |
| `token` | string \| null | No | The key's name, or its hint |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "tokens.rotate",
  "params": {
    "token": "ci-bot"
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
    "api_auth_required": false,
    "key_storage": "hash",
    "name": "ci-bot",
    "token": "sk-cluaiz-77e2…",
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
  "method": "tokens.rotate",
  "params": {
    "token": "ci-bot"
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
  "method": "tokens.rotate",
  "params": {
    "token": "ci-bot"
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

Owner only, not over MCP. The old key stops working at once. The new key is in this reply; with keys stored as hashes it cannot be shown again later.

- [`tokens.create`](tokens.create.md)
- [`tokens.list`](tokens.list.md)
- [`tokens.revoke`](tokens.revoke.md)
- [`tokens.show`](tokens.show.md)

## Implementation reference

- [api/src/cep/methods/tokens.rs](../../../../../api/src/cep/methods/tokens.rs)
