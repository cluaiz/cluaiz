---
method: "users.list"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "Every user this Engine knows"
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
    "method": "users.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "users": [
        {
          "id": "u_owner",
          "name": "Owner"
        }
      ]
    }
  }
errors: []
---

# users.list

Lists every user this Engine knows (owner only). A user is made the first time they call, or when an admin adds them to an organisation.
