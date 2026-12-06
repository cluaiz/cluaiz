---
method: "security.summary"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Per key and per client address: requests, denials, counts per result and last seen; an address that never signed in with a valid key is known: false"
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
    "method": "security.summary",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "ips": {
        "192.168.1.20": {
          "denied": 3,
          "known": false,
          "last_seen": "2026-12-06T10:01:00.000Z",
          "requests": 3,
          "results": {
            "bad_key": 3
          }
        }
      },
      "keys": {
        "ci-bot": {
          "denied": 1,
          "last_seen": "2026-12-06T10:02:00.000Z",
          "requests": 12,
          "results": {
            "ok": 11,
            "rate_limited": 1
          }
        }
      }
    }
  }
errors: []
---

# security.summary

Counts the access log per key and per client address: requests, denials, a count per result and the time last seen. An address that never signed in with a valid key is marked `known: false`, so an address that only sent wrong keys stands out. It reads the current `access.jsonl`; with `auth.access_log` = `denials` (the default) only refused requests are counted, so set it to `all` to count every request.

Related: [`security.access`](security.access.md), [`security.alerts`](security.alerts.md).
