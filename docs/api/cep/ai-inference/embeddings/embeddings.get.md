---
method: "embeddings.get"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "The vectors kept for one event of a session: model, dimensions, chunk, source and text hash of each, newest per chunk and model"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "include_vector"
    type: "boolean"
    req: false
    desc: "Include the vectors' numbers (default false)"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the event belongs to"
    example: "s_20261205_101500_ab12"
  - name: "target"
    type: "string"
    req: true
    desc: "The event whose vectors are wanted"
    example: "ev_1f2e"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.get",
    "params": {
      "session_id": "s_20261205_101500_ab12",
      "target": "ev_1f2e"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "vectors": [
        {
          "chunk": 0,
          "chunks": 1,
          "dims": 768,
          "hash": "8c3f1a2b4d5e6f70",
          "live": true,
          "model": "embeddinggemma-300m@313524224",
          "seq": 4,
          "source": "chat"
        }
      ]
    }
  }
errors:
  - code: -32004
    type: "session_not_found"
    when: "The caller may not open the session, or it does not exist"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# embeddings.get

Lists the vectors kept for one event: the newest per chunk and model, with model key, dimensions, source, text hash and the `seq` of the `embedding` event. `live` is false when a later event superseded or retracted the target; its vectors stay in the log but leave search.

## How it works

1. The caller must be able to open the session.
2. The session's log is read; `embedding` events whose `target` is the event are kept, the newest per (model, chunk).
3. With `include_vector`, each vector is decoded (`enc` `f16b64` or `f32b64`) and returned as numbers.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32004` / `session_not_found` | The caller may not open the session | Use a session from `sessions.list` |
| `-32010` / `session_store_unavailable` | The session's store did not answer | Check `storage.status`, then retry |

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
