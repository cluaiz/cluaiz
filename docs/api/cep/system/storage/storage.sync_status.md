---
method: "storage.sync_status"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Where each replica stands, what waits in each outbox, and where users, organisations and activity stand in each database store"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.sync_status",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "outboxes": {},
      "records": [
        {
          "last_error": null,
          "last_synced": "2026-12-03T10:05:00.000Z",
          "sent": 3,
          "store": "team-pg"
        }
      ],
      "replicas": [
        {
          "events_behind": 0,
          "last_error": null,
          "last_synced": "2026-12-03T10:05:00.000Z",
          "name": "team-pg",
          "sessions_behind": 0
        }
      ]
    }
  }
errors: []
---

# storage.sync_status

Where each replica stands (last sync, last error, chats and events behind) and what waits in each outbox of a remote primary.
