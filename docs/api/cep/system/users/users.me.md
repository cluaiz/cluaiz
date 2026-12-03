---
method: "users.me"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "The calling user and the organisations they belong to"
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
    "method": "users.me",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "orgs": [
        {
          "id": "org_u_owner",
          "name": "Owner (personal)",
          "personal": true,
          "role": "admin"
        }
      ],
      "user": {
        "id": "u_owner",
        "name": "Owner"
      }
    }
  }
errors: []
---

# users.me

Returns the calling user and the organisations they belong to, with their role in each. The owner token is the local user `u_owner`; the first call makes the user and its personal organisation `org_u_owner`.
