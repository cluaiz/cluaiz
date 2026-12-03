---
method: "projects.set_groups"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Saves the Work page's groups (the whole list)"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "groups"
    type: "any"
    req: true
    desc: "The Work page's groups as the app keeps them (names, order, colours)"
    example: [{"id":"g1","name":"Office"}]
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.set_groups",
    "params": {
      "groups": [
        {
          "id": "g1",
          "name": "Office"
        }
      ]
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "saved": true
    }
  }
errors:
  - code: -32006
    type: "too_large"
    when: "More than 1 MiB"
---

# projects.set_groups

Saves the Work page's groups (the whole list) in `<CLUAIZ_HOME>/config/work_groups.json`.
