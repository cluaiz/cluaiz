---
method: "storage.test_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Connects to a named store and does one read"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "name"
    type: "string"
    req: true
    desc: "The store's name"
    example: "team-pg"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.test_store",
    "params": {
      "name": "team-pg"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "name": "team-pg",
      "ok": true
    }
  }
errors:
  - code: -32010
    type: "session_store_unavailable"
    when: "The store could not be reached"
---

# storage.test_store

Connects to a named store and does one read (an object store: one small write and read).
