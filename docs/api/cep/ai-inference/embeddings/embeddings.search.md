---
method: "embeddings.search"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "embeddings"
summary: "Sessions, notes, project facts and documents most alike a text, by meaning, best first; only what the caller may open"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "k"
    type: "integer | null"
    req: false
    desc: "Results, 1 to 100 (default `embeddings.search.k`)"
    example: 3
  - name: "min_score"
    type: "number | null"
    req: false
    desc: "Lowest similarity, -1 to 1 (default `embeddings.search.min_score`)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this project"
    example: null
  - name: "query"
    type: "string"
    req: true
    desc: "The text to search for, 1 to 8000 characters"
    example: "which port do deploys use?"
  - name: "session_id"
    type: "string | null"
    req: false
    desc: "Only this session"
    example: null
  - name: "since"
    type: "string | null"
    req: false
    desc: "Only vectors written at or after this time (RFC 3339)"
    example: null
  - name: "sources"
    type: "string[]"
    req: false
    desc: "Only these sources: chat, summary, tool, note, fact, agent, document (default: all that are on)"
    example: null
  - name: "user"
    type: "string | null"
    req: false
    desc: "The notes of this user of an app (as the chat request's `user`); without it, the Engine's own user's"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "embeddings.search",
    "params": {
      "k": 3,
      "query": "which port do deploys use?"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "results": [
        {
          "chunk": 0,
          "model": "embeddinggemma-300m@313524224",
          "score": 0.82,
          "session": "s_20261205_101500_ab12",
          "source": "chat",
          "target": "ev_1f2e",
          "text": "Deploys go to port 8011."
        }
      ]
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`query` is empty or too long, `k` is out of range, or a source is unknown"
  - code: -32010
    type: "embedding_model_missing"
    when: "No installed embedding model for the requested sources"
  - code: -32010
    type: "embedding_failed"
    when: "The embedding model could not embed the query"
---

# embeddings.search

Finds the texts most alike a query by meaning: chat messages, compaction summaries, tool results (when that source is on), notes, project facts, messages of agents' sub-sessions and documents kept with `embeddings.put_document`.

## How it works

1. The requested sources (all that are on, by default) are grouped by the model each uses (`embeddings.model`, or a source's own `sources.<source>.model`).
2. The query is embedded once per model.
3. Every session the caller may open (filtered by `session_id`, `project_id`, `org_id`) is read; its vectors of that model are compared with the query (cosine). Vectors of another model are never compared.
4. While a new model is reindexing a session (less than `switch_at_coverage` of its texts embedded), that session answers with the old model's vectors and a query embedded by the old model, when it is still installed.
5. Notes are filtered to the caller's notes (`user`); a retracted or edited message leaves search, its newer version takes its place.
6. With `embeddings.search.backend_native` on, a store that can search itself (a plugin answering `store.vector_search`) is asked first; when it cannot, the Engine searches.

```mermaid
flowchart TD
    Q["query"] --> M["group sources by model"]
    M --> E["embed the query once per model"]
    E --> S["sessions the caller may open"]
    S --> C["cosine over live vectors of that model"]
    C --> R["best k from min_score"]
```

## Result

`results` is a list, best first. Each has `session`, `target` (the embedded event id), `chunk` (a long text is cut into parts of `chunk_chars`), `source`, `score` (cosine, -1 to 1), `model` (model id and file size), `text` (the chunk) and, for notes, facts and documents, `item` (the note id, `fact:<path>` or document `ref`).

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | Empty or too long query, `k` outside 1 to 100, an unknown source | Correct the request |
| `-32004` / `session_not_found` | `session_id` names a session the caller may not open | Use a session from `sessions.list` |
| `-32010` / `embedding_model_missing` | No installed embedding model for the requested sources | Install one, or set `embeddings.model` |
| `-32010` / `embedding_failed` | The model did not embed the query | Read the message; retry when the model is free |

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
