---
method: "orgs.add_member"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Adds a user to an organisation, or changes their role (admins)"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "role"
    type: "string | null"
    req: false
    desc: "`admin`, `member` or `viewer` (default member); ignored by `orgs.remove_member`"
    example: "member"
  - name: "user_id"
    type: "string"
    req: true
    desc: "The user"
    example: "u_sita"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.add_member",
    "params": {
      "org_id": "org_acme",
      "role": "member",
      "user_id": "u_sita"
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
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
---

# orgs.add_member

Adds a user to an organisation or changes their role (the owner and admins only). Roles: `admin` manages members and every session of the organisation; `member` opens and writes sessions shared with them or with the organisation; `viewer` opens what is shared with them or with the organisation and writes nothing (a chat or a write method answers `read_only` / needs `write`). The organisation's owner has the role `owner`. The user is made if the Engine does not know them yet. A personal organisation has no other members.
