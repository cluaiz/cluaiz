---
method: "storage.switch_primary"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Copies every session to another store, checks the counts, then makes it the default primary, as a task"
scope: "write"
execution: "task"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "to"
    type: "string"
    req: true
    desc: "The store that becomes the default primary"
    example: "local-db"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.switch_primary",
    "params": {
      "to": "local-db"
    }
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
errors:
  - code: -32602
    type: "invalid_params"
    when: "The store does not exist or keeps blobs only"
  - code: -32005
    type: "copy_incomplete"
    when: "Some sessions did not copy; the primary did not change"
---

# storage.switch_primary

Makes another store the default primary, as a task: every chat of the current primary is copied and checked first; only when every chat copied is the rule changed. The old store keeps its data until the user removes it.
