---
method: "embeddings.put_document"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "Keeps a document's text in a session for search (source document): a new `ref` is added, the same `ref` with other text replaces it; the queue embeds it by sections"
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
    desc: "The document's own key in the session (a file name, a URL); the same key replaces its text"
    example: "handbook.pdf"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the document is kept in"
    example: "s_20261205_101500_ab12"
  - name: "text"
    type: "string"
    req: true
    desc: "The document's text, 1 to 4,000,000 characters (an extraction from `/v1/files/ingest`)"
    example: "# Leave\nTwenty days a year."
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.put_document",
    "params": {
      "ref": "handbook.pdf",
      "session_id": "s_20261205_101500_ab12",
      "text": "# Leave\nTwenty days a year."
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "changed": true,
      "event": "ev_77aa",
      "ref": "handbook.pdf"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`ref` or `text` is empty or too long"
  - code: -32004
    type: "session_not_found"
    when: "The caller may not open the session, or it does not exist"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# embeddings.put_document

Keeps a document's text in a session so search finds it (source `document`). Extract the text first with `/v1/files/ingest`, then send it here with a `ref` of your choice (a file name, a URL).

## How it works

1. A new `ref` becomes a `document` event with the text; the same `ref` with other text becomes `document.edited`, which supersedes the old one; the same text changes nothing (`changed: false`).
2. The background queue embeds the document by sections: at each markdown heading, then in parts of `chunk_chars` with `overlap_chars` repeated.
3. Long texts are stored as blobs of the session, like any long event field.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | `ref` or `text` empty or too long | Shorten or split the document |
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
