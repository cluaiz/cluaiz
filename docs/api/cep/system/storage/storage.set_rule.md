---
method: "storage.set_rule"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Sets which stores keep chats: the Engine default, one project's chats or one chat"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string | null"
    req: false
    desc: "The project or chat id (not for `default`)"
    example: "c1"
  - name: "level"
    type: "string"
    req: true
    desc: "`default`, `project` or `chat`"
    example: "chat"
  - name: "rule"
    type: "any"
    req: false
    desc: "The rule; null removes a project or chat rule (it then follows the next level)"
    example: {"never_remote":true}
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.set_rule",
    "params": {
      "id": "c1",
      "level": "chat",
      "rule": {
        "never_remote": true
      }
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "c1",
      "level": "chat",
      "resolved": {
        "assets": null,
        "primary": "files",
        "replicas": []
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Unknown level, missing id, or the rule names a store that does not exist"
---

# storage.set_rule

Sets which stores keep chats: the Engine default, the chats of one project, or one chat; the nearest rule wins. A rule names a `primary`, any number of `replicas`, an `assets` store for blobs, or `never_remote: true` (the chat stays on this machine: only files and SQLite). A remote primary always gets a local outbox, so a network drop never blocks or loses a message. `rule: null` removes a project or chat rule.
