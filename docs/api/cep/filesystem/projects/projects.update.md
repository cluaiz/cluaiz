---
method: "projects.update"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Renames a project or changes the app's fields; names the revision it read"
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
    desc: "The app's own fields, replaced whole; null clears them; leave out to keep them"
    example: null
  - name: "id"
    type: "string"
    req: true
    desc: "The project's id"
    example: "office-report-a1b2c3"
  - name: "name"
    type: "string | null"
    req: false
    desc: "New name (a dedicated project's folder is renamed with it)"
    example: "Yearly report"
  - name: "revision"
    type: "integer"
    req: true
    desc: "The revision the caller read; a change to a newer project is refused"
    example: 1
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.update",
    "params": {
      "id": "office-report-a1b2c3",
      "name": "Yearly report",
      "revision": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "office-report-a1b2c3",
      "name": "Yearly report",
      "revision": 2
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
  - code: -32005
    type: "stale_revision"
    when: "The project changed since it was read"
---

# projects.update

Renames a project or replaces the app's fields (`app`). `revision` must be the revision the caller read; a change to a project that changed since is refused with `stale_revision`. Renaming a dedicated project renames its folder; chats name the project by id and keep working.
