---
method: "sessions.put_messages"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Saves the app's messages of a session: new and changed ones become new events; nothing is rewritten"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "messages"
    type: "any[]"
    req: true
    desc: "Message objects, each with a string `id`: new ones are added, changed ones get a new version"
    example: [{"id":"m1","sender":"user","text":"Hi"}]
  - name: "replace"
    type: "boolean"
    req: false
    desc: "The list is the whole session: messages missing from it are deleted from the view"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
  - name: "write_id"
    type: "string | null"
    req: false
    desc: "The same value on a retry: what the first try stored is not stored again"
    example: "w_81f2"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.put_messages",
    "params": {
      "messages": [
        {
          "id": "m1",
          "sender": "user",
          "text": "Hi"
        }
      ],
      "session_id": "c1",
      "write_id": "w_81f2"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "session_id": "c1",
      "total": 1,
      "written": 1
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "A message has no string `id`, or an id is sent twice"
  - code: -32004
    type: "session_not_found"
    when: "No session with this id: make one with sessions.create"
  - code: -32006
    type: "too_large"
    when: "More than 100 000 messages"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.put_messages

Saves the app's messages of a session. Each message object needs a string `id`; a new or changed message becomes one `app.message` event, an unchanged one writes nothing, and with `replace: true` a message missing from the list gets a deletion event. Nothing is rewritten. Send the same `write_id` when retrying after a network error, so the first attempt's events are not stored twice. When the session's remote store cannot be read at that moment, the messages are queued as sent and deletions wait for the next save.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.put_messages` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the session
2. Refuse more than 100,000 messages or a bad `write_id`
3. Find what changed against the App's message index (or the log when there is no index)
4. Write new and changed messages as new events (with `replace`, also deletions); nothing is rewritten
5. Make the log durable, give an unowned session to the caller, and return how many events were written

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the session"]
    P0 --> P1["Refuse more than 100,000 messages or a bad write_id"]
    P1 --> P2["Find what changed against the App's message index (or the log when …"]
    P2 --> P3["Write new and changed messages as new events (with replace, also …"]
    P3 --> P4["Make the log durable, give an unowned session to the caller, and …"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `messages` | any[] | Yes | Message objects, each with a string `id`: new ones are added, changed ones get a new version |
| `replace` | boolean | No | The list is the whole session: messages missing from it are deleted from the view |
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions |
| `write_id` | string \| null | No | The same value on a retry: what the first try stored is not stored again |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.put_messages",
  "params": {
    "messages": [
      {
        "id": "m1",
        "sender": "user",
        "text": "Hi"
      }
    ],
    "session_id": "c1",
    "write_id": "w_81f2"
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
    "session_id": "c1",
    "total": 1,
    "written": 1
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | A message has no string `id`, or an id is sent twice | Fix the value named in the message; the same request fails again |
| `-32004` / `session_not_found` | No session with this id: make one with sessions.create | Check the id (list the items first); it may have been removed |
| `-32006` / `too_large` | More than 100 000 messages | Send less: split the data or the list |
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
  "method": "sessions.put_messages",
  "params": {
    "messages": [
      {
        "id": "m1",
        "sender": "user",
        "text": "Hi"
      }
    ],
    "session_id": "c1",
    "write_id": "w_81f2"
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
  "method": "sessions.put_messages",
  "params": {
    "messages": [
      {
        "id": "m1",
        "sender": "user",
        "text": "Hi"
      }
    ],
    "session_id": "c1",
    "write_id": "w_81f2"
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

Idempotent: sending the same list again writes nothing. With `write_id`, a retried call reuses the same event ids. While a remote primary is down, the changes are queued.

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
- [`sessions.messages`](sessions.messages.md)
- [`sessions.page`](sessions.page.md)
- [`sessions.put_blob`](sessions.put_blob.md)
- [`sessions.revoke_grants`](sessions.revoke_grants.md)
- [`sessions.search`](sessions.search.md)
- [`sessions.set_header`](sessions.set_header.md)

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
