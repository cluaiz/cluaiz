---
method: "memory.set_header"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "memory"
summary: "Creates or changes a chat's header (title, project, the app's own fields)"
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
    desc: "The app's own fields for this chat (pinned, tags, model, …), replaced whole; null clears"
    example: null
  - name: "chat_id"
    type: "string"
    req: true
    desc: "The chat: the same value as `session_id` in chat completions"
    example: "c1"
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project the chat belongs to; null: no project; leave out to keep it"
    example: "office-report"
  - name: "title"
    type: "string | null"
    req: false
    desc: "New title; null clears it; leave out to keep it"
    example: "Quarterly report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "memory.set_header",
    "params": {
      "chat_id": "c1",
      "project_id": "office-report",
      "title": "Quarterly report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "c1",
      "last_seq": 12,
      "project_id": "office-report",
      "title": "Quarterly report"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`project_id` or the title is empty or too long"
  - code: -32010
    type: "chat_store_unavailable"
    when: "The chat's store could not be reached"
---

# memory.set_header

Creates or changes a chat's header. A field left out stays as it is; `null` clears it. Naming a project also records the chat's route, so the project's storage rule and the project's folder (for chat requests without `project_id`) apply to the chat from then on.
