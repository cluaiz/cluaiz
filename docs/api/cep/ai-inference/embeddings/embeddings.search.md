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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.search` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a `query` outside 1 to 8000 characters or a `k` outside 1 to 100 (default from settings `embeddings.search.k`)
2. With `session_id`, check that the caller may open it
3. Embed the query with each requested source's model
4. Compare it with the kept vectors of what the caller may open, within the session, project, organisation, sources and `since` filters
5. Return the best matches above `min_score`, best first

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a query outside 1 to 8000 characters or a k outside 1 to …"]
    P0 --> P1["With session_id, check that the caller may open it"]
    P1 --> P2["Embed the query with each requested source's model"]
    P2 --> P3["Compare it with the kept vectors of what the caller may open, …"]
    P3 --> P4["Return the best matches above min_score, best first"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `k` | integer \| null | No | Results, 1 to 100 (default `embeddings.search.k`) |
| `min_score` | number \| null | No | Lowest similarity, -1 to 1 (default `embeddings.search.min_score`) |
| `org_id` | string \| null | No | Only the sessions of this organisation |
| `project_id` | string \| null | No | Only the sessions of this project |
| `query` | string | Yes | The text to search for, 1 to 8000 characters |
| `session_id` | string \| null | No | Only this session |
| `since` | string \| null | No | Only vectors written at or after this time (RFC 3339) |
| `sources` | string[] | No | Only these sources: chat, summary, tool, note, fact, agent, document (default: all that are on) |
| `user` | string \| null | No | The notes of this user of an app (as the chat request's `user`); without it, the Engine's own user's |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.search",
  "params": {
    "k": 3,
    "query": "which port do deploys use?"
  }
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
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
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | `query` is empty or too long, `k` is out of range, or a source is unknown | Fix the value named in the message; the same request fails again |
| `-32010` / `embedding_model_missing` | No installed embedding model for the requested sources | Check that the store or model is reachable, then retry |
| `-32010` / `embedding_failed` | The embedding model could not embed the query | Check that the store or model is reachable, then retry |

Match on `error.code` and `error.data.type`, not on the message text.

## cURL

Save the request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

```python
import json, os, requests

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.search",
  "params": {
    "k": 3,
    "query": "which port do deploys use?"
  }
}''')
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=60,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"]))
print(reply["result"])
```

## JavaScript / Node.js

Keep the token in a trusted client, never in a public web page.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.search",
  "params": {
    "k": 3,
    "query": "which port do deploys use?"
  }
};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const reply = await response.json();
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

Needs an installed embedding model (`embedding_model_missing` otherwise). Texts the queue has not embedded yet are not found.

- [`embeddings.get`](embeddings.get.md)
- [`embeddings.put_document`](embeddings.put_document.md)
- [`embeddings.reindex`](embeddings.reindex.md)
- [`embeddings.retract_document`](embeddings.retract_document.md)
- [`embeddings.status`](embeddings.status.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
