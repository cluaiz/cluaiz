---
method: "artifacts.get"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "artifacts"
summary: "One item with its versions and its content; the owner on this machine also gets the path of the file"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "content"
    type: "boolean | null"
    req: false
    desc: "Also the content (default true)"
    example: null
  - name: "id"
    type: "string"
    req: true
    desc: "The item's id"
    example: "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
  - name: "version"
    type: "integer | null"
    req: false
    desc: "A version's number (default: the newest)"
    example: 1
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "artifacts.get",
    "params": {
      "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
      "version": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "artifact": {
        "created": "2026-12-25T10:15:02.000Z",
        "deleted": null,
        "extension": "md",
        "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
        "message_id": "m7",
        "pinned": false,
        "project_id": "office-report-a1b2c3",
        "session_id": "s_20261225_101500_k3p9",
        "size": 8120,
        "starred": false,
        "title": "Quarterly report",
        "type": "document",
        "updated": "2026-12-25T10:21:40.000Z",
        "version": 2
      },
      "path": "C:/Users/me/.cluaiz/workspace/office-report/artifacts/Quarterly report/versions/1.md",
      "text": "# Quarterly report\n",
      "versions": [
        {
          "created": "2026-12-25T10:15:02.000Z",
          "extension": "md",
          "made_by": "u_owner",
          "message_id": "m3",
          "number": 1,
          "session_id": "s_20261225_101500_k3p9",
          "size": 19
        }
      ]
    }
  }
errors:
  - code: -32004
    type: "artifact_not_found"
    when: "No item or version with this id that the caller may see"
  - code: -32004
    type: "artifact_file_missing"
    when: "The file was removed from its folder by hand"
---

# artifacts.get

Returns one item with the list of its versions and the content of one of them, as text or as base64 when it is not UTF-8.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `artifacts.get` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the item among those the caller may see
2. Read the asked version, the newest without version
3. Return item, versions, content; the path only for the owner on this machine

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the item among those the caller may see"]
    P0 --> P1["Read the asked version, the newest without version"]
    P1 --> P2["Return item, versions, content; the path only for the owner on this machine"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `content` | boolean \| null | No | Also the content (default true) |
| `id` | string | Yes | The item's id |
| `version` | integer \| null | No | A version's number (default: the newest) |

With `content: false` the answer has no `text` and no `data_base64`. Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "artifacts.get",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
    "version": 1
  }
}
```

## Response and field meanings

The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "artifact": {
      "created": "2026-12-25T10:15:02.000Z",
      "deleted": null,
      "extension": "md",
      "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
      "message_id": "m7",
      "pinned": false,
      "project_id": "office-report-a1b2c3",
      "session_id": "s_20261225_101500_k3p9",
      "size": 8120,
      "starred": false,
      "title": "Quarterly report",
      "type": "document",
      "updated": "2026-12-25T10:21:40.000Z",
      "version": 2
    },
    "path": "C:/Users/me/.cluaiz/workspace/office-report/artifacts/Quarterly report/versions/1.md",
    "text": "# Quarterly report\n",
    "versions": [
      {
        "created": "2026-12-25T10:15:02.000Z",
        "extension": "md",
        "made_by": "u_owner",
        "message_id": "m3",
        "number": 1,
        "session_id": "s_20261225_101500_k3p9",
        "size": 19
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32004` / `artifact_not_found` | No item or version with this id that the caller may see | Check the id (list the items first); it may have been removed for good, or its project may be closed to this caller |
| `-32004` / `artifact_file_missing` | The file was removed from its folder by hand | Another version may still be there (`version`); or remove the item |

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
  "method": "artifacts.get",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
    "version": 1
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
  "method": "artifacts.get",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
    "version": 1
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

- **`path`:** only for the owner calling from the Engine's own machine. An API key and a caller on another machine never get it. Behind a reverse proxy on the Engine's machine every caller looks local.
- **`session_id` and `message_id`:** null when the chat is gone or the caller may not open it.
- **Content is untrusted:** a page may hold scripts. Show it in a sandboxed frame.

- [`artifacts.save`](artifacts.save.md)
- [`artifacts.list`](artifacts.list.md)
- [`artifacts.update`](artifacts.update.md)
- [`artifacts.delete`](artifacts.delete.md)
- [`artifacts.restore`](artifacts.restore.md)
- [`artifacts.separate`](artifacts.separate.md)

## Implementation reference

- [api/src/cep/methods/artifacts.rs](../../../../../api/src/cep/methods/artifacts.rs)
- [agents/src/workspace/artifacts/](../../../../../agents/src/workspace/artifacts/)
