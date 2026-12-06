---
method: "security.alerts_read"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Marks security alerts read (all when `ids` is empty)"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "ids"
    type: "integer[]"
    req: false
    desc: "Alert ids; empty or absent: every alert"
    example: [3]
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.alerts_read",
    "params": {
      "ids": [
        3
      ]
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "marked": 1
    }
  }
errors: []
---

# security.alerts_read

Marks security alerts read. Send `ids` to mark those alerts; send no ids (or an empty list) to mark every alert. The reply says how many changed. Reading does not delete an alert: the file keeps the newest 500.

Related: [`security.alerts`](security.alerts.md).
