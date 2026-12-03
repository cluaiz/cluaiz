---
method: "sessions.page"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "A page of a session's events from the end, oldest first within the page"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "before_seq"
    type: "integer | null"
    req: false
    desc: "Events before this seq; the newest when left out"
    example: null
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most events (default 100, at most 5000)"
    example: 2
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.page",
    "params": {
      "limit": 2,
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "events": [
        {
          "kind": "message",
          "role": "user",
          "seq": 11,
          "text": "Hi"
        },
        {
          "kind": "message",
          "role": "assistant",
          "seq": 12,
          "text": "Hello"
        }
      ],
      "more": true,
      "session_id": "c1"
    }
  }
errors:
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.page

Returns up to `limit` events of a session before `before_seq`, oldest first within the page, read from the end of the log. Send the first seq of a page as `before_seq` to get the page before it; `more` says whether older events exist. Opening the last page costs about the same at 1,000 and 1,000,000 events (run 90).
