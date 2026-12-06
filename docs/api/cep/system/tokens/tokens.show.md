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

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | Neither `token` nor `index` was sent | Send one of them |
| `-32004` / `token_not_found` | No key matches | Read `tokens.list` for names and hints |
| `-32005` / `key_hashed` | The key is stored as a hash | Rotate it; the old key keeps working until you do |

Related: [`tokens.list`](tokens.list.md), [`tokens.rotate`](tokens.rotate.md), [`config.set`](../config/config.set.md) section `auth` (`key_storage`).
