---
method: "tokens.revoke"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "Removes an API key (by position, name, key or hint) without changing whether authentication is required"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: true
idempotent: false
params:
  - name: "index"
    type: "integer | null"
    req: false
    desc: "Or its position in `tokens.list`, from 1"
    example: 1
  - name: "token"
    type: "string | null"
    req: false
    desc: "The key's name, the key itself, or its hint (at least 4 visible trailing characters)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "tokens.revoke",
    "params": {
      "index": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "api_auth_required": true,
      "key_storage": "hash",
      "revoked": "ci-bot",
      "tokens": []
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Neither `token` nor `index` was sent"
  - code: -32004
    type: "token_not_found"
    when: "No key matches `token`, or `index` is out of range"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# tokens.revoke

Removes one API key, chosen by `index` (its position in `tokens.list`, from 1), or by `token`: its name, the key itself, or its hint (`sk-cluaiz-…9a1f` or `sk-****9a1f`, at least 4 visible trailing characters). A hint that matches two keys is refused. Only the owner may call it. The reply has `revoked` (the key's name, never the key) and the remaining list. Removing the last key leaves `api_auth.required` as it was; with authentication required and no key left, clients are refused until a new key is created with `tokens.create` or the owner turns authentication off.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | Neither `token` nor `index` was sent | Send one |
| `-32004` / `token_not_found` | No key matches, or the index is out of range | Read `tokens.list` again |
| `-32010` / `settings_not_saved` | permission.json could not be written | Nothing was removed; retry after fixing the problem |

Related: [`tokens.list`](tokens.list.md), [`tokens.rotate`](tokens.rotate.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `tokens.revoke` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Deletes data (see Limits) |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Take `index` (position in `tokens.list`, from 1) or `token` (name, key or hint); neither is `invalid_params`
2. Find the key; no match is `token_not_found`, a hint that matches two keys is refused
3. Remove it and save `permission.json`
4. Return the removed key's name and the keys left

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Take index (position in tokens.list, from 1) or token (name, key …"]
    P0 --> P1["Find the key; no match is token_not_found, a hint that matches two …"]
    P1 --> P2["Remove it and save permission.json"]
    P2 --> P3["Return the removed key's name and the keys left"]
    P3 --> R["JSON-RPC result or error"]
```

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
  "method": "tokens.revoke",
  "params": {
    "index": 1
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
    "api_auth_required": true,
    "key_storage": "hash",
    "revoked": "ci-bot",
    "tokens": []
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
  "method": "tokens.revoke",
  "params": {
    "index": 1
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
  "method": "tokens.revoke",
  "params": {
    "index": 1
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

Owner only, not over MCP. The key stops working at once; a request that still sends it gets 401. `api_auth.required` stays as it was, also when no key is left.

- [`tokens.create`](tokens.create.md)
- [`tokens.list`](tokens.list.md)
- [`tokens.rotate`](tokens.rotate.md)
- [`tokens.show`](tokens.show.md)

## Implementation reference

- [api/src/cep/methods/tokens.rs](../../../../../api/src/cep/methods/tokens.rs)
