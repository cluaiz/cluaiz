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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.retract_document` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the session
2. Read the session's live documents; refuse with `document_not_found` when `ref` is not one
3. Write a `document.retracted` event
4. Return the `ref`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the session"]
    P0 --> P1["Read the session's live documents; refuse with document_not_found …"]
    P1 --> P2["Write a document.retracted event"]
    P2 --> P3["Return the ref"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `ref` | string | Yes | The document's key given to `embeddings.put_document` |
| `session_id` | string | Yes | The session the document is kept in |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "embeddings.retract_document",
  "params": {
    "ref": "handbook.pdf",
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
    "ref": "handbook.pdf",
    "removed": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `document_not_found` | The session has no live document with this `ref` | Check the id (list the items first); it may have been removed |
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
  "method": "embeddings.retract_document",
  "params": {
    "ref": "handbook.pdf",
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
  "method": "embeddings.retract_document",
  "params": {
    "ref": "handbook.pdf",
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

Search no longer returns the document. The log keeps its text; `embeddings.put_document` with the same `ref` adds it again.

- [`embeddings.get`](embeddings.get.md)
- [`embeddings.put_document`](embeddings.put_document.md)
- [`embeddings.reindex`](embeddings.reindex.md)
- [`embeddings.search`](embeddings.search.md)
- [`embeddings.status`](embeddings.status.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
