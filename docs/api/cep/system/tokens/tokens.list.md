---
method: "tokens.list"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "The API keys (name, hint, created, expiry, last use, sources, scopes, groups, limits with remaining requests and reset time); never a key itself"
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
          "stored": "hash"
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
| `name` | The key's name; the key acts as the user `u_token_<name>` |
| `hint` | The prefix and the last 4 characters, such as `sk-cluaiz-…9a1f` |
| `stored` | `plain` (can be shown with `tokens.show`) or `hash` (cannot be shown again) |
| `created_at`, `expires_at`, `expired` | RFC 3339 times; `expires_at` null means no expiry |
| `last_used_at` | The last request with this key, from `config/api_key_usage.json` (written at most once a minute), or null |
| `sources`, `scopes`, `groups` | Where the key may be used from and which CEP methods it may call; empty lists mean all |
| `rate_limits` | The key's own limits, or null for the global `auth.rate_limit` |
| `limits` | Each limit that applies now, with `max_requests`, `window_seconds`, `remaining` and `reset_at` (Unix seconds when the window ends). Empty while no limit applies |

The reply also has `api_auth_required` (the saved toggle) and `key_storage` (the setting).

Related: [`tokens.create`](tokens.create.md), [`tokens.show`](tokens.show.md), [`tokens.rotate`](tokens.rotate.md), [`tokens.revoke`](tokens.revoke.md).
