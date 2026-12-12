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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.get` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may open the session (owner, a shared member, or the organisation by its `share`)
2. Read the session's events
3. Take the vectors whose target is `target`, newest per chunk and model
4. Return model, chunk, dimensions, source, text hash, seq and whether the target is still live; the numbers only with `include_vector`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may open the session (owner, a shared …"]
    P0 --> P1["Read the session's events"]
    P1 --> P2["Take the vectors whose target is target, newest per chunk and model"]
    P2 --> P3["Return model, chunk, dimensions, source, text hash, seq and …"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `include_vector` | boolean | No | Include the vectors' numbers (default false) |
| `session_id` | string | Yes | The session the event belongs to |
| `target` | string | Yes | The event whose vectors are wanted |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.get",
  "params": {
    "session_id": "s_20261205_101500_ab12",
    "target": "ev_1f2e"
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
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `session_not_found` | The caller may not open the session, or it does not exist | Check the id (list the items first); it may have been removed |
| `-32010` / `session_store_unavailable` | The session's store could not be reached | Check that the store or model is reachable, then retry |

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
  "method": "embeddings.get",
  "params": {
    "session_id": "s_20261205_101500_ab12",
    "target": "ev_1f2e"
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
  "method": "embeddings.get",
  "params": {
    "session_id": "s_20261205_101500_ab12",
    "target": "ev_1f2e"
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

Read only. A target without vectors returns an empty list; the queue may not have embedded it yet (`embeddings.status`).

- [`embeddings.put_document`](embeddings.put_document.md)
- [`embeddings.reindex`](embeddings.reindex.md)
- [`embeddings.retract_document`](embeddings.retract_document.md)
- [`embeddings.search`](embeddings.search.md)
- [`embeddings.status`](embeddings.status.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
