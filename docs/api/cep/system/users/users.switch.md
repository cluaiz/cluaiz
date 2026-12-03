---
method: "users.switch"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "Switches the organisation the caller works in (profile switch); new sessions go there"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "The organisation to work in; null: the personal organisation"
    example: "org_acme"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "users.switch",
    "params": {
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "working_org": "org_acme"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
---

# users.switch

Switches the organisation the caller works in, as a profile switch does in an app. New sessions of the caller go to that organisation and get its `default_share` setting. `org_id: null` goes back to the personal organisation. An organisation being deleted is not a working organisation.
