---
method: "sessions.put_messages"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Saves the app's messages of a session: new and changed ones become new events; nothing is rewritten"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "messages"
    type: "any[]"
    req: true
    desc: "Message objects, each with a string `id`: new ones are added, changed ones get a new version"
    example: [{"id":"m1","sender":"user","text":"Hi"}]
  - name: "replace"
    type: "boolean"
    req: false
    desc: "The list is the whole session: messages missing from it are deleted from the view"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
  - name: "write_id"
    type: "string | null"
    req: false
    desc: "The same value on a retry: what the first try stored is not stored again"
    example: "w_81f2"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.put_messages",
    "params": {
      "messages": [
        {
          "id": "m1",
          "sender": "user",
          "text": "Hi"
        }
      ],
      "session_id": "c1",
      "write_id": "w_81f2"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "session_id": "c1",
      "total": 1,
      "written": 1
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "A message has no string `id`, or an id is sent twice"
  - code: -32004
    type: "session_not_found"
    when: "No session with this id: make one with sessions.create"
  - code: -32006
    type: "too_large"
    when: "More than 100 000 messages"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.put_messages

Saves the app's messages of a session. Each message object needs a string `id`; a new or changed message becomes one `app.message` event, an unchanged one writes nothing, and with `replace: true` a message missing from the list gets a deletion event. Nothing is rewritten. Send the same `write_id` when retrying after a network error, so the first attempt's events are not stored twice. When the session's remote store cannot be read at that moment, the messages are queued as sent and deletions wait for the next save.
