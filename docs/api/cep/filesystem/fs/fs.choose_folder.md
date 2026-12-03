---
method: "fs.choose_folder"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "fs"
summary: "Opens the host folder picker and returns the chosen folder; the workspace stays as it is"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "fs.choose_folder",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "path": "C:/Users/me/Downloads"
    }
  }
errors:
  - code: -32002
    type: "forbidden"
    when: "The caller is not the owner (`data.needs: \"owner\"`): it opens a dialog on the host"
---

# fs.choose_folder

Opens the folder dialog on the Engine's machine and returns the folder the user chose, or `null` when the dialog is closed. Unlike `fs.pick_folder`, the Engine's workspace does not change, so an app can pick a folder for a project (`projects.link`) without moving the file tree or the chats of other projects.
