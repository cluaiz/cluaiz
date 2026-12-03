---
method: "storage.session_config"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Session stores and storage rules, secrets masked"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.session_config",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "default": {
        "primary": "files",
        "replicas": [
          "team-pg"
        ]
      },
      "projects": {},
      "sessions": {},
      "stores": {
        "team-pg": {
          "kind": "sql",
          "url": "postgres://user:****@db.example/sessions"
        }
      }
    }
  }
errors: []
---

# storage.session_config

Returns the chat stores and the rules that pick where chats are kept (`<CLUAIZ_HOME>/config/storage.json`). Passwords in URLs, tokens and key options are shown as `****`. With no file, every chat is kept in the built-in files store.
