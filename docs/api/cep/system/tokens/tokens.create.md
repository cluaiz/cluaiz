---
method: "tokens.create"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "tokens"
summary: "Makes a new named API key (at most `auth.max_api_keys`, default 5) with an optional expiry, sources, scopes, groups and limits; the key is in this reply"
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
    desc: "Or a custom expiry: RFC 3339, or a date YYYY-MM-DD (the end of that day, UTC); must be in the future"
    example: null
  - name: "expires_in_days"
    type: "integer | null"
    req: false
    desc: "Days until the key expires: 7, 30 or 90. Default: no expiry"
    example: 30
  - name: "groups"
    type: "array | null"
    req: false
    desc: "CEP method groups the key may call, e.g. [\"models\", \"sessions\"]. Default: all"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "The key's name: 1 to 40 letters, digits, - or _, unique; the key acts as the user `u_token_<name>`. Default: the first free `key<N>`"
    example: "ci-bot"
  - name: "rate_limits"
    type: "array | null"
    req: false
    desc: "The key's own limits, e.g. [{\"max_requests\": 60, \"window_seconds\": 60}]; replace `auth.rate_limit.limits`"
    example: null
  - name: "scopes"
    type: "array | null"
    req: false
    desc: "CEP scopes the key may use: read, write, exec, admin. Default: all"
    example: ["read"]
  - name: "sources"
    type: "string | null"
    req: false
    desc: "`any` (default, from every address the Engine listens on) or `loopback` (only from this machine)"
    example: "loopback"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "tokens.create",
    "params": {
      "expires_in_days": 30,
      "name": "ci-bot",
      "scopes": [
        "read"
      ],
      "sources": "loopback"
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
      "token": "sk-cluaiz-1f0c…",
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
      ],
      "user": "u_token_ci_bot"
    }
  }
errors:
  - code: -32005
    type: "token_limit"
    when: "There are `auth.max_api_keys` keys already: revoke one first or raise the setting"
  - code: -32602
    type: "invalid_params"
    when: "The name, expiry, sources, a scope, a group or a limit is not valid"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# tokens.create

Makes a new named API key. The key is in this reply (`token`). With `auth.key_storage` = `hash` the Engine keeps only its SHA-256 and a hint, so the reply is the only time the key is shown: copy it now. With `plain` (the default) [`tokens.show`](tokens.show.md) can show it again. Only the owner may call this. It does not turn API authentication on.

## Parameters

| Parameter | Default | Meaning |
|---|---|---|
| `name` | first free `key<N>` | 1 to 40 letters, digits, `-` or `_`, unique. The key acts as the user `u_token_<name>` |
| `expires_in_days` | no expiry | 7, 30 or 90 |
| `expires_at` | no expiry | Or a custom expiry: RFC 3339, or `YYYY-MM-DD` (the end of that day, UTC). Must be in the future. Not together with `expires_in_days` |
| `sources` | `any` | `loopback`: only requests from this machine are accepted (others get HTTP 403 `source_not_allowed`) |
| `scopes` | all | CEP scopes: `read`, `write`, `exec`, `admin`. Owner-only methods stay refused to every key |
| `groups` | all | CEP method groups, such as `["models", "sessions"]` |
| `rate_limits` | the global `auth.rate_limit` | The key's own limits, such as `[{"max_requests": 60, "window_seconds": 60}, {"max_requests": 5000, "window_seconds": 86400}]`. They apply even while `auth.rate_limit.enabled` is off |

`scopes` and `groups` apply to CEP (`/v1/cep`) only. The OpenAI and Ollama style routes stay open to every valid key. A client name or `User-Agent` can be faked, so a key cannot be limited to "only the CLI" or "only the App"; use `sources`, `scopes` and `groups`.

An expired key gets HTTP 401 with `"code": "token_expired"`. A key over a limit gets HTTP 429 with `Retry-After` and `X-RateLimit-Limit`, `X-RateLimit-Remaining` and `X-RateLimit-Reset`.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32005` / `token_limit` | There are `auth.max_api_keys` keys already (default 5) | Revoke one, or raise the setting |
| `-32602` / `invalid_params` | The name, expiry, sources, a scope, a group or a limit is not valid | The message names the field |
| `-32010` / `settings_not_saved` | permission.json could not be written | Nothing was added; fix the file system problem and retry |

Related: [`tokens.list`](tokens.list.md), [`tokens.rotate`](tokens.rotate.md), [`config.set`](../config/config.set.md) section `auth`.
