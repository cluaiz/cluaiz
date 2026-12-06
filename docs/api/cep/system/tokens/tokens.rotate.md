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
    desc: ""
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
          "stored": "hash"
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

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | No target, or the expiry is not valid | Fix the request |
| `-32004` / `token_not_found` | No key matches | Read `tokens.list` |
| `-32010` / `settings_not_saved` | permission.json could not be written | The old key is unchanged; fix the file system problem and retry |

Related: [`tokens.create`](tokens.create.md), [`tokens.revoke`](tokens.revoke.md).
