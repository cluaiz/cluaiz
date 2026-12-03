---
method: "storage.sync_now"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Sends what waits for replicas and outboxes, and changed users, organisations and activity, now, as a task"
scope: "write"
execution: "task"
mcp: true
owner_only: false
destructive: false
idempotent: false
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.sync_now",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "task": {
        "status": "working",
        "task_id": "t_5f0c…"
      }
    }
  }
errors: []
---

# storage.sync_now

Sends what waits for replicas and outboxes now and answers the new sync state, as a task.
