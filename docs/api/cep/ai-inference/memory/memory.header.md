---
method: "memory.header"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "memory"
summary: "A chat's header: title, project, times, last seq and the app's own fields"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "chat_id"
    type: "string"
    req: true
    desc: "The chat: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "memory.header",
    "params": {
      "chat_id": "c1"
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
    type: "chat_not_found"
    when: "The chat has no header and no events"
  - code: -32010
    type: "chat_store_unavailable"
    when: "The chat's store could not be reached"
---

# memory.header

Returns a chat's header: title, project, creation and last-change times, the seq of its last event, and the app's own fields (`app`). A chat with events but no header answers its id and last seq.
