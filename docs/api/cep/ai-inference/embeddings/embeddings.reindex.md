---
method: "embeddings.reindex"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "The background queue reads these sessions again and embeds every text without a vector of its source's current model (after a model or settings change, nothing is needed: the queue notices)"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "session_id"
    type: "string | null"
    req: false
    desc: "Only this session; without it, every session"
    example: "s_20261205_101500_ab12"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.reindex",
    "params": {
      "session_id": "s_20261205_101500_ab12"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "sessions_marked": 1
    }
  }
errors:
  - code: -32004
    type: "session_not_found"
    when: "The caller may not open the session, or it does not exist"
---

# embeddings.reindex

Makes the background queue read sessions again. The queue already notices new events, a changed model and changed settings by itself; this call is for a store whose data changed outside the Engine (for example a database restored from a backup).

## How it works

1. With `session_id`, only that session is marked; the caller must be able to open it.
2. Without it, every session is marked; this needs the owner.
3. The queue embeds every text without a vector of its source's current model, within the queue's limits (`batch_size`, `max_texts_per_minute`, idle mode).

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32002` / principal | Every session needs the owner | Name a `session_id`, or call as the owner |
| `-32004` / `session_not_found` | The caller may not open the session | Use a session from `sessions.list` |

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
