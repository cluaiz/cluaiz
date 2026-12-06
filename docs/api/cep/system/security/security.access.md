---
method: "security.access"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Access log lines (time, key or unknown, client address, user agent, route, result), newest first, with filters; never a key or a body"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "from"
    type: "string | null"
    req: false
    desc: "RFC 3339 UTC (`2026-12-06T10:00:00Z`): lines at or after"
    example: null
  - name: "ip"
    type: "string | null"
    req: false
    desc: "Only this client address"
    example: null
  - name: "key"
    type: "string | null"
    req: false
    desc: "Only this key name (`unknown` for wrong keys)"
    example: null
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "How many of the newest matching lines (default 100, at most 1000)"
    example: 1
  - name: "result"
    type: "string | null"
    req: false
    desc: "Only this result: ok, bad_key, expired, rate_limited, source_denied, scope_denied, app_denied"
    example: "bad_key"
  - name: "to"
    type: "string | null"
    req: false
    desc: "RFC 3339 UTC: lines before"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.access",
    "params": {
      "limit": 1,
      "result": "bad_key"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "lines": [
        {
          "ip": "192.168.1.20",
          "key": "unknown",
          "result": "bad_key",
          "route": "/v1/models",
          "ts": "2026-12-06T10:01:00.000Z",
          "user_agent": "curl/8.4"
        }
      ]
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`result` is not a known result"
---

# security.access

Reads the access log: one line per sign-in outcome of a request that used an API key or a wrong key. Each line has the time, the key name (or `unknown`), the client address (or `local` for the native pipe), the user agent, the route (or the CEP method for a refused call) and the result: `ok`, `bad_key`, `expired`, `rate_limited`, `source_denied`, `scope_denied` or `app_denied`. The log never holds a key, a hash of a key or a request body.

What is written depends on the setting `auth.access_log`: `denials` (default, refused requests only), `all` or `off`. The file is `access.jsonl` in the Cluaiz home, rotated at 10 MB with 3 old files kept; this method reads the current file.

## Filters

All are optional and combine: `key`, `ip`, `result`, `from` (at or after) and `to` (before), both RFC 3339 in UTC such as `2026-12-06T10:00:00Z`. `limit` is 100 by default, at most 1000. Lines come newest first.

Rate limits do not count from this log. They count from in-memory counters that are exact per window, so the log can be off or rotated without changing any limit.

Related: [`security.summary`](security.summary.md), [`security.alerts`](security.alerts.md), [`system.audit`](../system/system.audit.md).
