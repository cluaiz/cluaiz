---
method: "projects.open"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Records that a project was opened (the IDE's recent folders) and returns it"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The project's id"
    example: "downloads-a1b2c3"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.open",
    "params": {
      "id": "downloads-a1b2c3"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "downloads-a1b2c3",
      "opened": "2026-12-03T10:00:00.000Z"
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
---

# projects.open

Records the time a project was opened. Recent folders of the IDE are the projects ordered by `opened`.
