---
method: "sessions.messages"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "The app's messages of a session (newest version of each), oldest first; pages count from the end"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most messages, counted from the end (all when left out)"
    example: 50
  - name: "offset"
    type: "integer | null"
    req: false
    desc: "Skip this many of the newest messages first (older pages)"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.messages",
    "params": {
      "limit": 50,
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "messages": [
        {
          "id": "m1",
          "sender": "user",
          "text": "Hi"
        },
        {
          "id": "m2",
          "sender": "assistant",
          "text": "Hello"
        }
      ],
      "session_id": "c1",
      "total": 2
    }
  }
errors:
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.messages

Returns the app's view of a session: each message object as the app saved it with `sessions.put_messages`, in its newest version, in the order the messages first appeared, deleted ones left out. `limit` and `offset` count from the end, so `limit: 50` is the last 50 messages and `offset: 50, limit: 50` the 50 before them.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.messages` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may open the session (owner, a shared member, or the organisation by its `share`)
2. Read the session's log; long texts kept as blobs are read back
3. Build the App's view: each message's newest version, deletions left out, oldest first
4. Return the page: `limit` messages ending `offset` messages before the last

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may open the session (owner, a shared …"]
    P0 --> P1["Read the session's log; long texts kept as blobs are read back"]
    P1 --> P2["Build the App's view: each message's newest version, deletions …"]
    P2 --> P3["Return the page: limit messages ending offset messages before the last"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `limit` | integer \| null | No | Most messages, counted from the end (all when left out) |
| `offset` | integer \| null | No | Skip this many of the newest messages first (older pages) |
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.messages",
  "params": {
    "limit": 50,
    "session_id": "c1"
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
    "messages": [
      {
        "id": "m1",
        "sender": "user",
        "text": "Hi"
      },
      {
        "id": "m2",
        "sender": "assistant",
        "text": "Hello"
      }
    ],
    "session_id": "c1",
    "total": 2
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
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
  "method": "sessions.messages",
  "params": {
    "limit": 50,
    "session_id": "c1"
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
  "method": "sessions.messages",
  "params": {
    "limit": 50,
    "session_id": "c1"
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

Read only. Pages count from the end, so `offset: 0` is the newest page.

- [`sessions.create`](sessions.create.md)
- [`sessions.delete`](sessions.delete.md)
- [`sessions.events`](sessions.events.md)
- [`sessions.export`](sessions.export.md)
- [`sessions.get_blob`](sessions.get_blob.md)
- [`sessions.grants`](sessions.grants.md)
- [`sessions.header`](sessions.header.md)
- [`sessions.import`](sessions.import.md)
- [`sessions.index`](sessions.index.md)
- [`sessions.item`](sessions.item.md)
- [`sessions.list`](sessions.list.md)
- [`sessions.page`](sessions.page.md)
- [`sessions.put_blob`](sessions.put_blob.md)
- [`sessions.put_messages`](sessions.put_messages.md)
- [`sessions.revoke_grants`](sessions.revoke_grants.md)
- [`sessions.search`](sessions.search.md)
- [`sessions.set_header`](sessions.set_header.md)

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
