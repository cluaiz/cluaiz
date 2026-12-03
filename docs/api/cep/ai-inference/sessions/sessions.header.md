---
method: "sessions.header"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "A session's header: title, project, times, last seq and the app's own fields"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.header",
    "params": {
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": "2026-12-03T10:00:00.000Z",
      "id": "c1",
      "last_seq": 12,
      "project_id": null,
      "title": "Quarterly report",
      "updated": "2026-12-03T10:05:00.000Z"
    }
  }
errors:
  - code: -32004
    type: "session_not_found"
    when: "The session has no header and no events"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.header

Returns a session's header: title, project, creation and last-change times, the seq of its last event, and the app's own fields (`app`). A session with events but no header answers its id and last seq.
