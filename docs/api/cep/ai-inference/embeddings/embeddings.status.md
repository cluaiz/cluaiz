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
2. `queue.state` is `working`, `idle` (no work, or chat requests ran within `idle_after_seconds`), `waiting` (the per-minute limit), `failed` (resting after a batch that failed as a whole), `no_model` or `off`.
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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.status` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. With `session_id`, check that the caller may open it
2. Read the embedding settings and the model each source uses
3. Read the background queue's counters
4. With `session_id`, add that session's coverage per source

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["With session_id, check that the caller may open it"]
    P0 --> P1["Read the embedding settings and the model each source uses"]
    P1 --> P2["Read the background queue's counters"]
    P2 --> P3["With session_id, add that session's coverage per source"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string \| null | No | Coverage of this session per source |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.status",
  "params": {}
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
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
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `session_not_found` | The caller may not open the session, or it does not exist | Check the id (list the items first); it may have been removed |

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
  "method": "embeddings.status",
  "params": {}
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
  "method": "embeddings.status",
  "params": {}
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

Read only. `sessions_waiting` above 0 means the queue still has work.

- [`embeddings.get`](embeddings.get.md)
- [`embeddings.put_document`](embeddings.put_document.md)
- [`embeddings.reindex`](embeddings.reindex.md)
- [`embeddings.retract_document`](embeddings.retract_document.md)
- [`embeddings.search`](embeddings.search.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
