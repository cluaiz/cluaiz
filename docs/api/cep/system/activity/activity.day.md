---
method: "activity.day"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "The actions of one day, oldest first: model calls, tool steps, files, git commands, agent runs, sessions"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "date"
    type: "string | null"
    req: false
    desc: "`yyyy-mm-dd` (UTC); today when left out"
    example: "2026-12-03"
  - name: "kind"
    type: "string | null"
    req: false
    desc: "Only lines of this kind (`model_call`, `tool_call`, `file_change`, `command`, `agent_run`, …)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only lines of this organisation"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "activity.day",
    "params": {
      "date": "2026-12-03"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "date": "2026-12-03",
      "lines": [
        {
          "agent": "main",
          "input_tokens": 1489,
          "kind": "model_call",
          "model": "qwen3-4b-gguf-Q4_K_M",
          "ms": 1535,
          "org": "org_u_owner",
          "output_tokens": 13,
          "session": "s1",
          "ts": "2026-12-03T10:15:02.000Z",
          "user": "u_owner",
          "where": "local"
        }
      ]
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`date` is not yyyy-mm-dd"
---

# activity.day

Returns the actions of one day (UTC), oldest first: model calls with input and output tokens and time, tool steps, files the steps touched, git commits and pushes, agent runs, sessions deleted. Each line names its session, organisation, user, agent and model; no message text is kept. The owner sees every line; another user sees their own.
