---
method: "sessions.messages"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "The app's messages of a session (newest version of each), oldest first; pages count from the end"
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
    desc: "Most messages, counted from the end (all when left out)"
    example: 50
  - name: "offset"
    type: "integer | null"
    req: false
    desc: "Skip this many of the newest messages first (older pages)"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.messages",
    "params": {
      "limit": 50,
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "messages": [
        {
          "id": "m1",
          "sender": "user",
          "text": "Hi"
        },
        {
          "id": "m2",
          "sender": "assistant",
          "text": "Hello"
        }
      ],
      "session_id": "c1",
      "total": 2
    }
  }
errors:
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.messages

Returns the app's view of a session: each message object as the app saved it with `sessions.put_messages`, in its newest version, in the order the messages first appeared, deleted ones left out. `limit` and `offset` count from the end, so `limit: 50` is the last 50 messages and `offset: 50, limit: 50` the 50 before them.
