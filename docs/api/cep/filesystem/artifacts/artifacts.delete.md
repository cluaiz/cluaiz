---
method: "artifacts.delete"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "artifacts"
summary: "Deletes an item with all its versions"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: true
idempotent: true
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The item's id"
    example: "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
  - name: "mode"
    type: "\"bin\" | \"permanent\" | null"
    req: false
    desc: "`bin` or `permanent`; without it the setting `delete.mode` counts"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "artifacts.delete",
    "params": {
      "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
      "went": "bin"
    }
  }
errors:
  - code: -32004
    type: "artifact_not_found"
    when: "No item or version with this id that the caller may see"
  - code: -32002
    type: "forbidden"
    when: "The item is of another user, who shared its chat; or the OS refused access (`os_permission_denied`): another program holds the file, or the folder is not writable"
  - code: -32010
    type: "filesystem_error"
    when: "The disk is full or could not be written; the item is as before"
  - code: -32005
    type: "no_bin"
    when: "`mode` was `bin` and no Recycle Bin or Trash takes it: nothing was deleted"
---

# artifacts.delete

Deletes an item with all its versions, into the bin of the system or permanently.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `artifacts.delete` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | Yes |
| Side effects | Moves the folder of the item into the bin, or removes it |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the item among those the caller may open
2. Remember which saves were in it, so that a late save brings nothing back
3. Move its folder into the bin, or remove it

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the item among those the caller may open"]
    P0 --> P1["Remember which saves were in it, so that a late save brings nothing back"]
    P1 --> P2["Move its folder into the bin, or remove it"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `id` | string | Yes | The item's id |
| `mode` | "bin" \| "permanent" \| null | No | `bin` moves it into the Recycle Bin or Trash of this machine, from where the user can put it back; `permanent` frees the disk at once. Left out: the saved setting `delete.mode` ([`config.set`](../../system/config/config.set.md)), and where no bin takes it, permanently. The item of another person than the user of this machine never goes into its bin. |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "artifacts.delete",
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
    "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
    "went": "bin"
  }
}
```

`went` is `bin` or `permanent`: what happened to the folder.

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32004` / `artifact_not_found` | No item or version with this id that the caller may see | Check the id (list the items first); it may have been deleted, or it belongs to somebody else |
| `-32002` / `forbidden` | The item is of another user, who shared its chat; or the OS refused access (`os_permission_denied`): another program holds the file, or the folder is not writable | Ask its owner. Close the file in the other program, or fix the rights of the folder |
| `-32005` / `no_bin` | `mode` was `bin` and no Recycle Bin or Trash takes it (a server without a desktop, a thing larger than the bin, the item of another person); nothing was deleted | Send `permanent`, or leave `mode` out |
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
  "method": "artifacts.delete",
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
  "method": "artifacts.delete",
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

- **Whose item:** only its owner can do this. Who sees it because its chat was shared gets `forbidden`.
- **Late saves:** a window that is still open may save the same content again; [`artifacts.save`](artifacts.save.md) answers `artifact_deleted`. New content is saved as a new item.
- **Open files:** when another program holds a file of the item open on Windows, the call is an error and the item stays whole.
- **Put back:** a folder that the user puts back from the bin is the item again, with its versions.
- **Files of the user:** a file somebody else put in the item's folder goes into the bin with it; a permanent delete leaves it, with the folder.

- [`artifacts.save`](artifacts.save.md)
- [`artifacts.list`](artifacts.list.md)
- [`artifacts.get`](artifacts.get.md)
- [`artifacts.update`](artifacts.update.md)
- [`artifacts.restore`](artifacts.restore.md)
- [`artifacts.separate`](artifacts.separate.md)

## Implementation reference

- [api/src/cep/methods/artifacts.rs](../../../../../api/src/cep/methods/artifacts.rs)
- [agents/src/workspace/artifacts/](../../../../../agents/src/workspace/artifacts/)
