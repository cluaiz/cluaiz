---
method: "orgs.delete"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Marks an organisation for deletion after its `delete_after_days` setting (default 30) (admins); nothing is removed now, users and their other organisations stay"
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
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.delete",
    "params": {
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "deleting_after": "2027-01-02T10:00:00.000Z",
      "id": "org_acme"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32602
    type: "invalid_params"
    when: "A personal organisation is not deleted"
---

# orgs.delete

Marks an organisation for deletion after its `delete_after_days` setting (default 30, set with `orgs.update`) (admins only). Nothing is removed by the call: its sessions stay readable for admins until `deleting_after`, and users and their other organisations are never touched. A personal organisation is not deleted.

The server checks at start and then every hour. Once `deleting_after` has passed it removes every session of the organisation (with its agents, blobs and saved KV, as `sessions.delete` does) and then the organisation's folder (`org.json`, `AGENTS.md`, memory, skills). A user whose active organisation it was goes back to their personal one. When a session cannot be removed, the organisation is kept and the next check tries again.
