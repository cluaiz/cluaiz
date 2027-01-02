---
method: "artifacts.list"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "artifacts"
summary: "The items of the caller and of the chats that were shared with them, newest content first, in pages"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "after"
    type: "string | null"
    req: false
    desc: "`next` of the page before"
    example: null
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most items (default 50, at most 500)"
    example: 1
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only this organisation (the caller's personal one for Personal)"
    example: null
  - name: "personal"
    type: "boolean"
    req: false
    desc: "Only items without a project that the caller may open"
    example: null
  - name: "pinned"
    type: "boolean | null"
    req: false
    desc: "Only pinned (true) or only not pinned (false) ones"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "Only this project"
    example: null
  - name: "query"
    type: "string | null"
    req: false
    desc: "Part of the title, in any case"
    example: null
  - name: "starred"
    type: "boolean | null"
    req: false
    desc: "Only starred (true) or only not starred (false) ones"
    example: null
  - name: "type"
    type: "string | null"
    req: false
    desc: "Only this type: `page`, `drawing`, `document`, `picture`, `table`, `slides` or `file`"
    example: "document"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "artifacts.list",
    "params": {
      "limit": 1,
      "type": "document"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "artifacts": [
        {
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
        }
      ],
      "next": "2026-12-25T10:21:40.000Z|a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
      "total": 12
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`type` is not a known one"
---

# artifacts.list

Lists the items of the caller, and those of the chats that were shared with them, in every project and without one, newest content first. `owner` says whose an item is.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `artifacts.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the records of the items
2. Leave out the items of other people
3. Keep what the filters ask for, newest content first
4. Return one page, the total and the cursor of the next page

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the records of the items"]
    P0 --> P1["Leave out the items of other people"]
    P1 --> P2["Keep what the filters ask for, newest content first"]
    P2 --> P3["Return one page, the total and the cursor of the next page"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `after` | string \| null | No | `next` of the page before |
| `limit` | integer \| null | No | Most items (default 50, at most 500) |
| `org_id` | string \| null | No | Only this organisation (the caller's personal one for Personal) |
| `personal` | boolean | No | Only items without a project that the caller may open |
| `pinned` | boolean \| null | No | Only pinned (true) or only not pinned (false) ones |
| `project_id` | string \| null | No | Only this project |
| `query` | string \| null | No | Part of the title, in any case |
| `starred` | boolean \| null | No | Only starred (true) or only not starred (false) ones |
| `type` | string \| null | No | Only this type: `page`, `drawing`, `document`, `picture`, `table`, `slides` or `file` |

Filters are combined: every one that is sent must hold. Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "artifacts.list",
  "params": {
    "limit": 1,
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
    "artifacts": [
      {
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
      }
    ],
    "next": "2026-12-25T10:21:40.000Z|a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10",
    "total": 12
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | `type` is not a known one | Fix the field named in `error.data` |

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
  "method": "artifacts.list",
  "params": {
    "limit": 1,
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
  "method": "artifacts.list",
  "params": {
    "limit": 1,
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

- **Pages:** send `next` as `after`. A page goes on after the last item of the page before, so an item saved in between moves nothing.
- **Order:** `updated` is the time of the newest content. A star, a pin or a new title does not change it.
- **Projects and chats:** `project_id`, `session_id` and `message_id` are null when the project or the chat is gone, or when the caller may not open it. A star and a pin are the caller's own.
- **Shared:** an item goes with its chat. Who may open the chat sees the item once the chat was shared with them, and no longer when it is closed again. An item with a version from a chat that was not shared stays with its owner. Nobody else gets it, the admins of the organisation included.
- **By hand:** a folder that was removed or put back outside Cluaiz shows in the next list; there is no index to repair. A folder whose name is not the id of an item is left alone.

- [`artifacts.save`](artifacts.save.md)
- [`artifacts.get`](artifacts.get.md)
- [`artifacts.update`](artifacts.update.md)
- [`artifacts.delete`](artifacts.delete.md)
- [`artifacts.restore`](artifacts.restore.md)
- [`artifacts.separate`](artifacts.separate.md)

## Implementation reference

- [api/src/cep/methods/artifacts.rs](../../../../../api/src/cep/methods/artifacts.rs)
- [agents/src/workspace/artifacts/](../../../../../agents/src/workspace/artifacts/)
