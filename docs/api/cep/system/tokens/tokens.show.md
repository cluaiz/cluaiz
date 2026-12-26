---
method: "tokens.show"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "The full key of a key stored plain (`auth.key_storage` = plain); a hashed key cannot be shown. Audited"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "index"
    type: "integer | null"
    req: false
    desc: "Or its position in `tokens.list`, from 1"
    example: null
  - name: "token"
    type: "string | null"
    req: false
    desc: "The key's name, the key itself, or its hint (at least 4 visible trailing characters)"
    example: "ci-bot"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "tokens.show",
    "params": {
      "token": "ci-bot"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "name": "ci-bot",
      "token": "sk-cluaiz-1f0c…"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Neither `token` nor `index` was sent"
  - code: -32004
    type: "token_not_found"
    when: "No key matches"
  - code: -32005
    type: "key_hashed"
    when: "The key is stored as a hash: it cannot be shown again; rotate it for a new key"
---

# tokens.show

Shows the full key of an API key that is stored plain. Only the owner may call it, and every call is written to the CEP audit log (`system.audit`), because it reveals a secret.

## How it works

1. Find the key by `token` (name, key or hint) or by `index` (its position in `tokens.list`, from 1).
2. A key stored plain (`auth.key_storage` = `plain`, the default) is returned in full.
3. A key stored as a hash is refused with `key_hashed`: the Engine keeps only its SHA-256 and cannot rebuild the key. Use [`tokens.rotate`](tokens.rotate.md) to get a new key under the same name.

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> F{"Key found by token or index?"}
    F -- "no" --> N["token_not_found"]
    F -- "yes" --> K{"How is the key stored?"}
    K -- "plain" --> R["Name and full key"]
    K -- "hash" --> H["key_hashed: rotate it for a new key"]
```

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | Neither `token` nor `index` was sent | Send one of them |
| `-32004` / `token_not_found` | No key matches | Read `tokens.list` for names and hints |
| `-32005` / `key_hashed` | The key is stored as a hash | Rotate it; the old key keeps working until you do |

Related: [`tokens.list`](tokens.list.md), [`tokens.rotate`](tokens.rotate.md), [`config.set`](../config/config.set.md) section `auth` (`key_storage`).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `tokens.show` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `index` | integer \| null | No | Or its position in `tokens.list`, from 1 |
| `token` | string \| null | No | The key's name, the key itself, or its hint (at least 4 visible trailing characters) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "tokens.show",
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
    "name": "ci-bot",
    "token": "sk-cluaiz-1f0c…"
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
  "method": "tokens.show",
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
  "method": "tokens.show",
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

Owner only, not over MCP. Works only for keys stored plain (`auth.key_storage` = `plain`); use `tokens.rotate` for a new key when a hashed key is lost.

- [`tokens.create`](tokens.create.md)
- [`tokens.list`](tokens.list.md)
- [`tokens.revoke`](tokens.revoke.md)
- [`tokens.rotate`](tokens.rotate.md)

## Implementation reference

- [api/src/cep/methods/tokens.rs](../../../../../api/src/cep/methods/tokens.rs)
