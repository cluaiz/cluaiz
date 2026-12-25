---
method: "sessions.files"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "The files the user sent in the chats the caller may open, newest first, in pages: names and places, not their content"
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
    desc: "Most files (default 50, at most 500)"
    example: 1
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "Only the chats of this project"
    example: null
  - name: "query"
    type: "string | null"
    req: false
    desc: "Part of the file's name, in any case"
    example: null
  - name: "type"
    type: "string | null"
    req: false
    desc: "The start of the media type: `image/`, `application/pdf`"
    example: "application/pdf"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.files",
    "params": {
      "limit": 1,
      "type": "application/pdf"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "building": false,
      "files": [
        {
          "date": "2026-12-25T10:15:02.000Z",
          "message_id": "m3",
          "name": "budget.pdf",
          "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
          "session_id": "s_20261225_101500_k3p9",
          "size": 48213,
          "type": "application/pdf"
        }
      ],
      "next": "2026-12-25T10:15:02.000Z|s_20261225_101500_k3p9|m3|0",
      "total": 7
    }
  }
errors: []
---

# sessions.files

Lists the files the user sent in every chat the caller may open: name, type, size, date, and the message each one is in. The content stays in its chat.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.files` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes |
| Side effects | Keeps the names and hashes of the files per chat in `memory/file_index/`, so the next call reads no log. It writes no content |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the chats the caller may open
2. For about half a second, make the lists that are missing or older than their chat
3. Keep what the filters ask for, newest message first
4. Return one page, the total, the cursor and whether lists are still missing

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the chats the caller may open"]
    P0 --> P1["For about half a second, make the lists that are missing or older than their chat"]
    P1 --> P2["Keep what the filters ask for, newest message first"]
    P2 --> P3["Return one page, the total, the cursor and whether lists are still missing"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `after` | string \| null | No | `next` of the page before |
| `limit` | integer \| null | No | Most files (default 50, at most 500) |
| `project_id` | string \| null | No | Only the chats of this project |
| `query` | string \| null | No | Part of the file's name, in any case |
| `type` | string \| null | No | The start of the media type: `image/`, `application/pdf` |

Filters are combined: every one that is sent must hold. Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.files",
  "params": {
    "limit": 1,
    "type": "application/pdf"
  }
}
```

## Response and field meanings

The example shows the shape; ids, counts and times depend on your Engine.

A row has `session_id`, `message_id`, `name`, `type`, `size` and `date` (when the message was sent). Where the content is:

| Field | When | Read it with |
|---|---|---|
| `ref` | The message names a kept blob, or holds the content itself: `previewUrl` is a data URL, or a sound or video without a preview has its `audio_url` or `video_url` part | `sessions.get_blob` with the row's `session_id` and `ref` |
| `url` | The file was sent as an address; shown without its query | the address |
| neither | The message does not hold the content, or it is not known which part belongs to the file | open the chat at `message_id` |

For content inside a message, `ref` is `sha256:` and the hash of the bytes. The message itself is not changed, so its `previewUrl` is still the data URL and not this `ref`: find an attachment of a message by name, size and type, or by the hash of its content.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "building": false,
    "files": [
      {
        "date": "2026-12-25T10:15:02.000Z",
        "message_id": "m3",
        "name": "budget.pdf",
        "session_id": "s_20261225_101500_k3p9",
        "size": 48213,
        "type": "application/pdf"
      }
    ],
    "next": "2026-12-25T10:15:02.000Z|s_20261225_101500_k3p9|m3|0",
    "total": 7
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |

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
  "method": "sessions.files",
  "params": {
    "limit": 1,
    "type": "application/pdf"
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
  "method": "sessions.files",
  "params": {
    "limit": 1,
    "type": "application/pdf"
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

- **`building: true`:** some chats are not listed yet, so `files` and `total` are not complete. Show what is there and call again; each call goes on where the last one ended. This happens on the first use, or after many chats changed.
- **Follows the chat:** a file of an edited, retried or deleted message is not listed any more; deleting a chat removes its list.
- **Access:** as `sessions.list`, checked at every call. `total` and `building` count only chats the caller may open.
- **Not listed:** temporary chats, and chats an app keeps itself (`storage: "external"`): the Engine does not store them.
- **Pages:** send `next` as `after`. A file that arrives in between is newer, so it moves nothing.
- For what the AI made, see [`artifacts.list`](../../filesystem/artifacts/artifacts.list.md).

- [`sessions.list`](sessions.list.md)
- [`sessions.messages`](sessions.messages.md)
- [`sessions.get_blob`](sessions.get_blob.md)

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
- [agents/src/memory/file_index.rs](../../../../../agents/src/memory/file_index.rs)
