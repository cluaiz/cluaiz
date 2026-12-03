---
method: "sessions.set_header"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Creates or changes a session's header (title, project, the app's own fields)"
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
    desc: "The app's own fields for this session (pinned, tags, model, …), replaced whole; null clears"
    example: null
  - name: "members"
    type: "array | null"
    req: false
    desc: "Users who may open it when `share` is `members`"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "The organisation the session belongs to (one the caller is a member of); a new session gets the caller's personal organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project the session belongs to; null: no project; leave out to keep it"
    example: "office-report"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
  - name: "share"
    type: "string | null"
    req: false
    desc: "Who may open it: `owner`, `members` (the users in `members`) or `org` (every member of its organisation). Only its owner or an admin of its organisation changes this"
    example: null
  - name: "title"
    type: "string | null"
    req: false
    desc: "New title; null clears it; leave out to keep it"
    example: "Quarterly report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.set_header",
    "params": {
      "project_id": "office-report",
      "session_id": "c1",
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
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.set_header

Creates or changes a session's header. A field left out stays as it is; `null` clears it. Naming a project also records the session's route, so the project's storage rule and the project's folder (for chat requests without `project_id`) apply to the session from then on.
