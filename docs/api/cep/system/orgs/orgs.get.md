---
method: "orgs.get"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "One organisation the caller belongs to, with its rules (AGENTS.md)"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.get",
    "params": {
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "org_acme",
      "name": "Acme",
      "rules": "Answer in English."
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
---

# orgs.get

Returns one organisation the caller belongs to, with its members and its rules (`AGENTS.md`). An organisation the caller is not in answers `org_not_found`, so its existence is not told.

Rules come from the configured primary. Files primary reads the native
`AGENTS.md`; database primary reads its organisation-scoped rule record. An
absent rule is empty. A failed primary read returns an error.
