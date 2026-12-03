---
method: "memory.messages"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "memory"
summary: "The app's messages of a chat (newest version of each), oldest first; pages count from the end"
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
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "memory.messages",
    "params": {
      "chat_id": "c1",
      "limit": 50
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "chat_id": "c1",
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
      "total": 2
    }
  }
errors:
  - code: -32010
    type: "chat_store_unavailable"
    when: "The chat's store could not be reached"
---

# memory.messages

Returns the app's view of a chat: each message object as the app saved it with `memory.put_messages`, in its newest version, in the order the messages first appeared, deleted ones left out. `limit` and `offset` count from the end, so `limit: 50` is the last 50 messages and `offset: 50, limit: 50` the 50 before them.
