---
method: "activity.rebuild"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "Makes every month's totals and the overview again from the day files"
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
    "method": "activity.rebuild",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "lines": 1520
    }
  }
errors: []
---

# activity.rebuild

Makes every month's totals and the overview again from the day files (`memory/activity/<yyyy-mm>/<yyyy-mm-dd>.jsonl`) and returns how many lines were read.
