---
method: "orgs.list"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Organisations the caller belongs to"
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
    "method": "orgs.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "orgs": [
        {
          "created": "2026-12-03T10:00:00.000Z",
          "id": "org_acme",
          "members": [
            {
              "role": "member",
              "user": "u_sita"
            }
          ],
          "name": "Acme",
          "owner": "u_owner",
          "personal": false
        }
      ]
    }
  }
errors: []
---

# orgs.list

Lists the organisations the caller owns or is a member of. `personal` marks the caller's own organisation, made with the user.
