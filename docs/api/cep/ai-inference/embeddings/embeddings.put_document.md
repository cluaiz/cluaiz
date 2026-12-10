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

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `embeddings.put_document` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a `ref` outside 1 to 512 characters or a `text` outside 1 to 4,000,000
2. Check that the caller may write to the session
3. Read the session's live documents
4. Add the document, or replace the one with the same `ref` when its text differs
5. Return the document's event and whether anything changed

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a ref outside 1 to 512 characters or a text outside 1 to …"]
    P0 --> P1["Check that the caller may write to the session"]
    P1 --> P2["Read the session's live documents"]
    P2 --> P3["Add the document, or replace the one with the same ref when its …"]
    P3 --> P4["Return the document's event and whether anything changed"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `ref` | string | Yes | The document's own key in the session (a file name, a URL); the same key replaces its text |
| `session_id` | string | Yes | The session the document is kept in |
| `text` | string | Yes | The document's text, 1 to 4,000,000 characters (an extraction from `/v1/files/ingest`) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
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
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "changed": true,
    "event": "ev_77aa",
    "ref": "handbook.pdf"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | `ref` or `text` is empty or too long | Fix the value named in the message; the same request fails again |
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
  "method": "embeddings.put_document",
  "params": {
    "ref": "handbook.pdf",
    "session_id": "s_20261205_101500_ab12",
    "text": "# Leave\nTwenty days a year."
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
  "method": "embeddings.put_document",
  "params": {
    "ref": "handbook.pdf",
    "session_id": "s_20261205_101500_ab12",
    "text": "# Leave\nTwenty days a year."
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

The background queue embeds the text by sections later; search finds it once it is embedded. The same `ref` with the same text changes nothing.

- [`embeddings.get`](embeddings.get.md)
- [`embeddings.reindex`](embeddings.reindex.md)
- [`embeddings.retract_document`](embeddings.retract_document.md)
- [`embeddings.search`](embeddings.search.md)
- [`embeddings.status`](embeddings.status.md)

## Implementation reference

- [api/src/cep/methods/embeddings.rs](../../../../../api/src/cep/methods/embeddings.rs)
