---
method: "storage.set_store"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Adds or changes a named session store; it is connected once before it is saved"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "connect_timeout_seconds"
    type: "integer | null"
    req: false
    desc: "Seconds a call waits to reach a remote database before it fails (default 3)"
    example: null
  - name: "database"
    type: "string | null"
    req: false
    desc: "Database name (document stores; default `cluaiz`)"
    example: null
  - name: "down_for_seconds"
    type: "integer | null"
    req: false
    desc: "Seconds calls fail at once after a failed call, while the outbox retries (default 15)"
    example: null
  - name: "kind"
    type: "string"
    req: true
    desc: "`files`, `sql`, `document`, `objects` or `plugin`"
    example: "sql"
  - name: "name"
    type: "string"
    req: true
    desc: "The store's name: 1 to 64 letters, digits, - or _ (`files` is the built-in store)"
    example: "local-db"
  - name: "options"
    type: "object"
    req: false
    desc: "Object store options (keys, region, endpoint)"
    example: null
  - name: "token"
    type: "string | null"
    req: false
    desc: "Bearer token (plugin stores)"
    example: null
  - name: "url"
    type: "string | null"
    req: false
    desc: "Connection URL: `sqlite:C:/data/sessions.db`, `postgres://…`, `mysql://…`, `mongodb://…`, `s3://bucket/prefix`, `http://…` (plugin)"
    example: "sqlite:C:/Users/me/sessions.db"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.set_store",
    "params": {
      "kind": "sql",
      "name": "local-db",
      "url": "sqlite:C:/Users/me/sessions.db"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "name": "local-db",
      "saved": true
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Bad name, kind or URL"
  - code: -32010
    type: "session_store_unavailable"
    when: "The store could not be reached with these details"
---

# storage.set_store

Adds or changes a named chat store: `sql` (a `sqlite:`, `postgres://` or `mysql://` URL), `document` (`mongodb://`), `objects` (blobs only: `s3://`, `gs://`, `az://`, `file://`, with `options`), `plugin` (a JSON-RPC store over `http(s)://`, with `token`) or another `files` folder. The store is connected once before it is saved. A `****` sent back in place of a secret keeps the stored secret.
