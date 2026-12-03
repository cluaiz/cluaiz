---
method: "storage.copy"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Copies sessions from one store to another and checks each copy, as a task (pull from a replica on a new machine)"
scope: "write"
execution: "task"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "from"
    type: "string"
    req: true
    desc: "Store to copy from"
    example: "team-pg"
  - name: "session_ids"
    type: "array | null"
    req: false
    desc: "Only these sessions (all sessions of `from` when left out)"
    example: null
  - name: "to"
    type: "string"
    req: true
    desc: "Store to copy to"
    example: "files"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.copy",
    "params": {
      "from": "team-pg",
      "to": "files"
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
  - code: -32010
    type: "session_store_unavailable"
    when: "A store could not be reached"
---

# storage.copy

Copies chats from one store to another, as a task, and checks each copy (same event count and last seq in both). Used on a new machine to pull chats from a replica into the primary. Sending the same chats twice adds nothing.
