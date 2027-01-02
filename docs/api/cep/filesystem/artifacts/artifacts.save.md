---
method: "artifacts.save"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "artifacts"
summary: "Saves something a chat made as an item of the caller: once per key and content, else as a new version or a new item"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "data_base64"
    type: "string | null"
    req: false
    desc: "The content as standard base64 (send this or `text`)"
    example: null
  - name: "extension"
    type: "string"
    req: true
    desc: "`html`, `svg`, `md`, `png`: 1 to 10 letters and digits"
    example: "md"
  - name: "id"
    type: "string | null"
    req: false
    desc: "The item the user had open: the content becomes a version of it"
    example: null
  - name: "key"
    type: "string"
    req: true
    desc: "The client's own text for the message and the place in it, at most 200 bytes. The same key and content again change nothing"
    example: "m7:0"
  - name: "message_id"
    type: "string | null"
    req: false
    desc: "The message it is in"
    example: "m7"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The chat that made it. A chat the Engine does not keep (a temporary one) is refused"
    example: "s_20261225_101500_k3p9"
  - name: "text"
    type: "string | null"
    req: false
    desc: "The content as text (send this or `data_base64`)"
    example: "# Quarterly report\n"
  - name: "title"
    type: "string"
    req: true
    desc: "Shown on the card; cut at 200 characters"
    example: "Quarterly report"
  - name: "type"
    type: "string"
    req: true
    desc: "`page`, `drawing`, `document`, `picture`, `table`, `slides` or `file`"
    example: "document"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "artifacts.save",
    "params": {
      "extension": "md",
      "key": "m7:0",
      "message_id": "m7",
      "session_id": "s_20261225_101500_k3p9",
      "text": "# Quarterly report\n",
      "title": "Quarterly report",
      "type": "document"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "artifact": {
        "created": "2026-12-25T10:15:02.000Z",
        "extension": "md",
        "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
        "message_id": "m7",
        "org_id": "org_u_owner",
        "owner": "u_owner",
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
      "saved": "version"
    }
  }
errors:
  - code: -32002
    type: "forbidden"
    when: "The OS refused access (`os_permission_denied`): another program holds the file, or the folder is not writable"
  - code: -32010
    type: "filesystem_error"
    when: "The disk is full or could not be written; the item is as before"
  - code: -32004
    type: "session_not_found"
    when: "The Engine does not keep this chat (a temporary chat), or the caller may not open it"
  - code: -32004
    type: "artifact_deleted"
    when: "The same key and content were in an item that was deleted since: a window that saves late brings nothing back"
  - code: -32602
    type: "invalid_params"
    when: "Both or neither of `text` / `data_base64`, or a field that is not valid"
  - code: -32006
    type: "too_large"
    when: "Larger than the setting `artifacts.max_file_mb`"
---

# artifacts.save

Saves something the AI made in a chat (a page, a drawing, a document, a picture) as an item of its own. The Engine decides whether it is the same item again, a new version or a new item, so two windows that show one chat do not make two items.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `artifacts.save` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | Yes |
| Side effects | Writes the folder of one item |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a chat the Engine does not keep, or one the caller may not open
2. Find the project of the chat, if the caller may open it
3. Same key and content as before: change nothing, answer same; when that item was deleted, refuse
4. The item named by id, else the item of the same chat, type, extension and title: add a version
5. Else make a new item

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a chat the Engine does not keep, or one the caller may not open"]
    P0 --> P1["Find the project of the chat, if the caller may open it"]
    P1 --> P2["Same key and content as before: change nothing, answer same; when that item was deleted, refuse"]
    P2 --> P3["The item named by id, else the item of the same chat, type, extension and title: add a version"]
    P3 --> P4["Else make a new item"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `data_base64` | string \| null | No | The content as standard base64 (send this or `text`) |
| `extension` | string | Yes | `html`, `svg`, `md`, `png`: 1 to 10 letters and digits |
| `id` | string \| null | No | The item the user had open: the content becomes a version of it |
| `key` | string | Yes | The client's own text for the message and the place in it, at most 200 bytes. The same key and content again change nothing |
| `message_id` | string \| null | No | The message it is in |
| `session_id` | string | Yes | The chat that made it. A chat the Engine does not keep (a temporary one) is refused |
| `text` | string \| null | No | The content as text (send this or `data_base64`) |
| `title` | string | Yes | Shown on the card; cut at 200 characters |
| `type` | string | Yes | `page`, `drawing`, `document`, `picture`, `table`, `slides` or `file` |

`key` is the client's own name for the place of the content, for example the message id and the number of the code block. The Engine remembers the last 1000 saves of an item. Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "artifacts.save",
  "params": {
    "extension": "md",
    "key": "m7:0",
    "message_id": "m7",
    "session_id": "s_20261225_101500_k3p9",
    "text": "# Quarterly report\n",
    "title": "Quarterly report",
    "type": "document"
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
    "saved": "version"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32002` / `forbidden` | The OS refused access (`os_permission_denied`): another program holds the file, or the folder is not writable | Close the file in the other program, or fix the rights of the folder |
| `-32010` / `filesystem_error` | The disk is full or could not be written; the item is as before | Free space or fix the disk, then send the same request again |
| `-32004` / `session_not_found` | The Engine does not keep this chat (a temporary chat), or the caller may not open it | Do not save from a temporary chat; for a kept chat, check the id |
| `-32004` / `artifact_deleted` | The same key and content were in an item that was deleted since: a window that saves late brings nothing back | Leave it; new content, or the same under a new `key`, is saved |
| `-32602` / `invalid_params` | Both or neither of `text` / `data_base64`, or a field that is not valid | Fix the field named in `error.data` |
| `-32006` / `too_large` | Larger than the setting `artifacts.max_file_mb` | Send a smaller file, or raise the setting (`config.set`) |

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
  "method": "artifacts.save",
  "params": {
    "extension": "md",
    "key": "m7:0",
    "message_id": "m7",
    "session_id": "s_20261225_101500_k3p9",
    "text": "# Quarterly report\n",
    "title": "Quarterly report",
    "type": "document"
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
  "method": "artifacts.save",
  "params": {
    "extension": "md",
    "key": "m7:0",
    "message_id": "m7",
    "session_id": "s_20261225_101500_k3p9",
    "text": "# Quarterly report\n",
    "title": "Quarterly report",
    "type": "document"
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

- **After a delete:** the same key and content is refused (`artifact_deleted`), and new content that names the deleted item becomes a new item. When the folder of the item is put back, for example from the bin of the system, it is an item as before.
- **Whose it is:** the item belongs to the caller, also in a shared project or a shared chat, and those who may open its chat read it once that chat is shared. Only the owner changes it. It stays with its owner when the chat, the project or the organisation goes.
- **Title:** it is shown as sent (one line, at most 200 characters) and never decides a path; the file gets a safe name made from it. After a rename by the user, the title the chat uses still finds the item.
- **Where:** `<CLUAIZ_HOME>/workspace/.artifact/<id>/`, for every project and without one. The `fs.*` methods do not open this folder for anybody; the owner on this machine gets the path of a file from [`artifacts.get`](artifacts.get.md).
- **Content:** it is stored and given back, never opened or run.
- **Size:** `artifacts.max_file_mb` (25). The request itself is limited by the server's request size.

- [`artifacts.list`](artifacts.list.md)
- [`artifacts.get`](artifacts.get.md)
- [`artifacts.update`](artifacts.update.md)
- [`artifacts.delete`](artifacts.delete.md)
- [`artifacts.restore`](artifacts.restore.md)
- [`artifacts.separate`](artifacts.separate.md)

## Implementation reference

- [api/src/cep/methods/artifacts.rs](../../../../../api/src/cep/methods/artifacts.rs)
- [agents/src/workspace/artifacts/](../../../../../agents/src/workspace/artifacts/)
