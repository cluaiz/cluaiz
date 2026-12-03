---
method: "projects.groups"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "The Work page's groups"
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
    "method": "projects.groups",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "groups": [
        {
          "id": "g1",
          "name": "Office"
        }
      ]
    }
  }
errors: []
---

# projects.groups

Returns the Work page's groups as the app saved them.
