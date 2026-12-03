---
method: "storage.remove_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Removes a named session store from the settings (its data stays where it is)"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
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
    "method": "storage.remove_store",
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
      "removed": true
    }
  }
errors:
  - code: -32005
    type: "store_in_use"
    when: "A rule still names the store"
  - code: -32004
    type: "store_not_found"
    when: "No store with that name"
---

# storage.remove_store

Removes a named store from the settings. Its data stays where it is. Refused while a rule still names the store.
