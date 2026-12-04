---
method: "sessions.create"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Makes a new session with an id from the Engine (`s_<date>_<time>_<4 random>`); clients never make session ids"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "kind"
    type: "string | null"
    req: false
    desc: "`chat` (default) or `run`; an agent's session is made by `agents.set`"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "The organisation (one the caller is a member of); the caller's working organisation when left out"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project the session belongs to"
    example: "office-report"
  - name: "share"
    type: "string | null"
    req: false
    desc: "Who may open it: `owner`, `members` or `org`; the organisation's `default_share` when left out"
    example: null
  - name: "title"
    type: "string | null"
    req: false
    desc: "Title"
    example: "Quarterly report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.create",
    "params": {
      "project_id": "office-report",
      "title": "Quarterly report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": "2026-12-04T10:15:00.000Z",
      "id": "s_20261204_101500_k3p9",
      "kind": "chat",
      "last_seq": 0,
      "org_id": "org_u_owner",
      "owner": "u_owner",
      "project_id": "office-report",
      "title": "Quarterly report",
      "updated": "2026-12-04T10:15:00.000Z"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`project_id`, the title, `share` or `kind` is not valid, or the caller is not a member of `org_id`"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.create

Makes a new session and returns its header. The Engine makes the id (`s_<yyyymmdd>_<hhmmss>_<4 random lowercase letters or digits>`, local time, so ids sort by start time); a client never chooses it. Use the returned `id` as `session_id` in chat requests, `sessions.put_messages` and `agents.set`.

The caller becomes the `owner`. Without `org_id` the session goes into the caller's working organisation (`users.switch`); with `org_id` the caller must be a member. Without `share`, the organisation's `default_share` is used. `kind` is `chat` (default) or `run`; an agent's own session is made by `agents.set`. With `project_id`, the session is routed to that project's storage rule.
