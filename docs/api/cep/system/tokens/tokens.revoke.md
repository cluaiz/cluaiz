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
