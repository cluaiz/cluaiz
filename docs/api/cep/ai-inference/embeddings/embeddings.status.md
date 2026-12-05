---
method: "embeddings.status"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "The embedding settings in use, the model of each source, the background queue's counters, and with `session_id` that session's coverage per source"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "session_id"
    type: "string | null"
    req: false
    desc: "Coverage of this session per source"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.status",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "enabled": true,
      "queue": {
        "batches": 30,
        "errors": 0,
        "running": true,
        "sessions_checked": 12,
        "sessions_waiting": 0,
        "state": "idle",
        "texts_embedded": 120
      },
      "sources": {
        "chat": {
          "enabled": true,
          "model": "embeddinggemma-300m@313524224"
        }
      }
    }
  }
errors:
  - code: -32004
    type: "session_not_found"
    when: "The caller may not open the session, or it does not exist"
---

# embeddings.status

Shows which sources are embedded and with which model, and what the background queue has done since the Engine started. With `session_id`, it also shows that session's coverage per source: chunks, chunks with a vector of the current model, and the model that serves search there (`serving`).

## How it works

1. `sources.<source>.choice` is the setting ("auto" or a model id); `model` is the key of the installed model it resolves to (null: no model).
2. `queue.state` is `working`, `idle` (no work, or chat requests ran within `idle_after_seconds`), `waiting` (the per-minute limit), `no_model` or `off`.
3. `queue.texts_embedded`, `batches`, `errors` and `last_error` count from the Engine's start; `sessions_waiting` is the number of sessions whose log changed since the queue last read them.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32004` / `session_not_found` | The caller may not open `session_id` | Use a session from `sessions.list` |

## Related operations

- [`embeddings.search`](embeddings.search.md): search by meaning.
- [`embeddings.status`](embeddings.status.md): models, queue and coverage.
- [`embeddings.reindex`](embeddings.reindex.md): read sessions again.
- [`embeddings.put_document`](embeddings.put_document.md): keep a document for search.
- [`config.set`](../../system/config/config.set.md) with `section: "embeddings"`: the settings.

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
- [api/src/handlers/embedding_index.rs](../../../../../api/src/handlers/embedding_index.rs)
- [agents/src/memory/embeddings.rs](../../../../../agents/src/memory/embeddings.rs)
