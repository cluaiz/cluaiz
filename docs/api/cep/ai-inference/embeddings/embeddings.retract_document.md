---
method: "embeddings.retract_document"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "Takes a document out of search: a `document.retracted` event; the log keeps its text"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "ref"
    type: "string"
    req: true
    desc: "The document's key given to `embeddings.put_document`"
    example: "handbook.pdf"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the document is kept in"
    example: "s_20261205_101500_ab12"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.retract_document",
    "params": {
      "ref": "handbook.pdf",
      "session_id": "s_20261205_101500_ab12"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "ref": "handbook.pdf",
      "removed": true
    }
  }
errors:
  - code: -32004
    type: "document_not_found"
    when: "The session has no live document with this `ref`"
  - code: -32004
    type: "session_not_found"
    when: "The caller may not open the session, or it does not exist"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# embeddings.retract_document

Takes a document out of search. A `document.retracted` event names the document's live event; its vectors leave search at once. The log keeps the text, as it keeps every event; deleting the session removes everything.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32004` / `document_not_found` | No live document with this `ref` | List with `embeddings.search` (`sources: ["document"]`) |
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
