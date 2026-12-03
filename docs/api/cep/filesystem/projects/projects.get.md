---
method: "projects.get"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "One project by id"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The project's id"
    example: "office-report-a1b2c3"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.get",
    "params": {
      "id": "office-report-a1b2c3"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "office-report-a1b2c3",
      "kind": "dedicated",
      "name": "Office report",
      "revision": 1
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
---

# projects.get

Returns one project by its id. The id never changes, also when the project is renamed.
