---
method: "orgs.update"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Changes an organisation's name or rules (admins)"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "name"
    type: "string | null"
    req: false
    desc: "New name"
    example: null
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "rules"
    type: "string | null"
    req: false
    desc: "The organisation's rules (`AGENTS.md`), replaced whole; sent before every session's own rules"
    example: "Answer in English."
  - name: "settings"
    type: "any"
    req: false
    desc: "The organisation's own choices, replaced whole: `delete_after_days` (default 30), `default_share` for new sessions (`owner`, `members` or `org`)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.update",
    "params": {
      "org_id": "org_acme",
      "rules": "Answer in English."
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

# orgs.update

Changes an organisation's name or its rules (admins only). Rules are replaced
whole in the configured primary and replicas through the existing outbox, with
a native copy at `memory/orgs/<id>/AGENTS.md`. An empty string clears the rules.
A save error can follow an earlier successful store write; it does not roll
that write back. Organisation removal deletes the saved rule record too.
