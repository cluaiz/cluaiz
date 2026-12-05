---
method: "orgs.remove_member"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Takes a user out of an organisation (admins); their sessions stay theirs"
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
    example: null
  - name: "user_id"
    type: "string"
    req: true
    desc: "The user"
    example: "u_sita"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.remove_member",
    "params": {
      "org_id": "org_acme",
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

# orgs.remove_member

Takes a user out of an organisation (admins only). Sessions they own stay theirs; sessions shared with the organisation are no longer open to them.
