---
method: "projects.link"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "A folder as a project: the project that already has it, else a new linked project"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields (icon, cover, theme, favorite, groups), for a new project"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "Name (default: the folder's name)"
    example: null
  - name: "path"
    type: "string"
    req: true
    desc: "An absolute folder path; the project that already has it is returned"
    example: "C:/Users/me/Downloads"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.link",
    "params": {
      "path": "C:/Users/me/Downloads"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": true,
      "project": {
        "id": "downloads-a1b2c3",
        "kind": "linked",
        "path": "C:/Users/me/Downloads"
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Not an absolute path to a folder"
  - code: -32002
    type: "forbidden"
    when: "The folder is outside the caller's roots (`data.needs: \"roots\"`)"
---

# projects.link

Makes a folder a project. When a project already has that folder (in any spelling of the path), that project is returned with `created: false`, so the IDE and Work share one project per folder. A folder elsewhere becomes a linked project: its own folder in the workspace is named after its id and holds only its agent files and the link; the files stay where they are. A folder directly in the workspace becomes a dedicated project in place.
