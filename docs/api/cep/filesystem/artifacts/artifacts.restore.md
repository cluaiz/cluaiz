---
method: "artifacts.restore"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "artifacts"
summary: "Takes an item out of Trash; with `version`, makes that version's content the newest version"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The item's id"
    example: "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
  - name: "version"
    type: "integer | null"
    req: false
    desc: "Make this version's content the newest version"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "artifacts.restore",
    "params": {
      "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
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
    }
  }
errors:
  - code: -32004
    type: "artifact_not_found"
    when: "No item or version with this id that the caller may see"
  - code: -32002
    type: "forbidden"
    when: "The caller only reads this project (`data.needs: \"write\"`), or the OS refused access (`os_permission_denied`)"
  - code: -32010
    type: "filesystem_error"
    when: "The disk is full or could not be written; the item is as before"
---

# artifacts.restore

Takes an item out of Trash. With `version`, the content of that version becomes the newest version; the versions in between stay.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `artifacts.restore` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the item; with version, adds a version |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the item and check that the caller may write in its project
2. Take it out of Trash
3. With an older version: add its content as a new version

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the item and check that the caller may write in its project"]
    P0 --> P1["Take it out of Trash"]
    P1 --> P2["With an older version: add its content as a new version"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `id` | string | Yes | The item's id |
| `version` | integer \| null | No | Make this version's content the newest version |

Without `version`, or with the number of the newest one, the content stays as it is. Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "artifacts.restore",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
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
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32004` / `artifact_not_found` | No item or version with this id that the caller may see | Check the id (list the items first); it may have been removed for good, or its project may be closed to this caller |
| `-32002` / `forbidden` | The caller only reads this project (`data.needs: "write"`), or the OS refused access (`os_permission_denied`) | Ask the project's owner for the member role; for `os_permission_denied`, fix the rights of the folder |
| `-32010` / `filesystem_error` | The disk is full or could not be written; the item is as before | Free space or fix the disk, then send the same request again |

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
  "method": "artifacts.restore",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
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
  "method": "artifacts.restore",
  "params": {
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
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

Going back is a new version, so it can be undone the same way.

- [`artifacts.save`](artifacts.save.md)
- [`artifacts.list`](artifacts.list.md)
- [`artifacts.get`](artifacts.get.md)
- [`artifacts.update`](artifacts.update.md)
- [`artifacts.delete`](artifacts.delete.md)
- [`artifacts.separate`](artifacts.separate.md)

## Implementation reference

- [api/src/cep/methods/artifacts.rs](../../../../../api/src/cep/methods/artifacts.rs)
- [agents/src/workspace/artifacts/](../../../../../agents/src/workspace/artifacts/)
