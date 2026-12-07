---
method: "security.alerts"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Security alerts (rate_limited, bad_key_burst, new_ip, expires_soon), newest first; each is also the event security.alert_raised"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "How many of the newest (default 100, at most 500)"
    example: null
  - name: "unread_only"
    type: "boolean"
    req: false
    desc: "Only alerts not marked read"
    example: true
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.alerts",
    "params": {
      "unread_only": true
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "alerts": [
        {
          "at": "2026-12-06T10:05:00+00:00",
          "id": 3,
          "ip": "192.168.1.30",
          "key": "ci-bot",
          "kind": "new_ip",
          "message": "API key 'ci-bot' was used from a new address 192.168.1.30",
          "read": false
        }
      ]
    }
  }
errors: []
---

# security.alerts

Lists security alerts, newest first. The Engine raises an alert when:

- a key hits one of its request limits (`rate_limited`);
- more than `auth.alert_bad_keys_per_minute` (default 10) wrong keys come from one address in one minute (`bad_key_burst`);
- a key is used from an address it never used before (`new_ip`);
- a key is used within `auth.alert_expiry_days` (default 7) of its expiry (`expires_soon`).

The same alert (kind, key and address) is not raised again within 10 minutes. Each alert is also sent as the Engine event `security.alert_raised`, which clients read with [`system.events`](../system/system.events.md). The App shows these events the way it shows agent notifications, and the CLI shows the list with `cluaiz security alerts`. Alerts are kept in `security-alerts.json` in the Cluaiz home (the newest 500), so they survive a restart; the event ring does not.

`unread_only` returns only alerts not marked read; `limit` is 100 by default, at most 500. Mark alerts read with [`security.alerts_read`](security.alerts_read.md).
