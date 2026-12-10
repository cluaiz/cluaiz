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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.reindex` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. With `session_id`, check that the caller may open it; without it, only the owner may call
2. Mark the session (or every session) for the background queue
3. Return how many sessions were marked

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["With session_id, check that the caller may open it; without it, …"]
    P0 --> P1["Mark the session (or every session) for the background queue"]
    P1 --> P2["Return how many sessions were marked"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string \| null | No | Only this session; without it, every session |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.reindex",
  "params": {
    "session_id": "s_20261205_101500_ab12"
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
    "sessions_marked": 1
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
  "method": "embeddings.reindex",
  "params": {
    "session_id": "s_20261205_101500_ab12"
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
  "method": "embeddings.reindex",
  "params": {
    "session_id": "s_20261205_101500_ab12"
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

Returns at once; the queue does the work in the background. After a model or settings change nothing is needed: the queue notices by itself.

- [`embeddings.get`](embeddings.get.md)
- [`embeddings.put_document`](embeddings.put_document.md)
- [`embeddings.retract_document`](embeddings.retract_document.md)
- [`embeddings.search`](embeddings.search.md)
- [`embeddings.status`](embeddings.status.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
