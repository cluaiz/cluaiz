---
method: "projects.create"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Creates a project with its own folder in the workspace"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields (icon, cover, theme, favorite, groups)"
    example: null
  - name: "name"
    type: "string"
    req: true
    desc: "The project's name; its folder is named after it in kebab case"
    example: "Office report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.create",
    "params": {
      "name": "Office report"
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
  - code: -32602
    type: "invalid_params"
    when: "The name is empty or too long"
---

# projects.create

Creates a project with its own folder in the workspace, named after the project in kebab case (`Office Report` → `office-report`, `office-report-2` when that name is taken).
