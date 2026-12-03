---
method: "projects.remove"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Takes a project out of the list; no file is deleted (its project.json is renamed)"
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
    "method": "projects.remove",
    "params": {
      "id": "downloads-a1b2c3"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "files_kept": true,
      "id": "downloads-a1b2c3",
      "removed": true
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
---

# projects.remove

Takes a project out of the list without deleting any file: its `project.json` is renamed to `project.removed.json`. The folder and, for a linked project, the linked files stay.
