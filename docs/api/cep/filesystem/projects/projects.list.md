---
method: "projects.list"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Projects of the workspace, newest change first"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "projects": [
        {
          "folder": "C:/Users/me/.cluaiz/workspace/office-report",
          "id": "office-report-a1b2c3",
          "kind": "dedicated",
          "name": "Office report",
          "revision": 1,
          "work_dir": "C:/Users/me/.cluaiz/workspace/office-report"
        }
      ]
    }
  }
errors: []
---

# projects.list

Lists the projects in `<CLUAIZ_HOME>/workspace/`: every folder there with `.agents/project.json`. Nothing else stores the list. `folder` holds the project's agent files (`.agents/`); `work_dir` is where its files are: the folder itself, or the folder a linked project points at.
