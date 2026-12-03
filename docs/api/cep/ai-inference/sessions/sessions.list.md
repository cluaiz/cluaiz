---
method: "sessions.list"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Stored sessions (their headers), most recently updated first"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most sessions (default 500, at most 5000)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this project"
    example: "office-report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.list",
    "params": {
      "project_id": "office-report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "sessions": [
        {
          "created": "2026-12-03T10:00:00.000Z",
          "id": "c1",
          "last_seq": 12,
          "project_id": "office-report",
          "title": "Quarterly report",
          "updated": "2026-12-03T10:05:00.000Z"
        }
      ]
    }
  }
errors: []
---

# sessions.list

Lists stored sessions by their headers, newest change first, across every store the storage rules name (`storage.*`). A session logged before headers existed is listed with the times of its first and last event. `project_id` keeps one project's sessions.
