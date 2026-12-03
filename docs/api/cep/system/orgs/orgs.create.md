---
method: "orgs.create"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Makes an organisation; the caller is its owner and admin"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "name"
    type: "string"
    req: true
    desc: "Shown name"
    example: "Acme"
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Id (`org_` and letters, digits, `_`, `-`); made from the name when left out"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.create",
    "params": {
      "name": "Acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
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
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The name is empty or the id is not valid"
  - code: -32009
    type: "org_exists"
    when: "An organisation with this id exists"
---

# orgs.create

Makes an organisation. The caller is its owner and admin. Without `org_id` the id is made from the name (`Acme` becomes `org_acme`). Sessions join it with `sessions.set_header` (`org_id`).
