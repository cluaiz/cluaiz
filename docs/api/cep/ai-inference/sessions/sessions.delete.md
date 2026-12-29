---
method: "sessions.delete"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Deletes a session's event log, ledger, saved KV, context reports and Chat Map"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: true
idempotent: false
params:
  - name: "mode"
    type: "\"bin\" | \"permanent\" | null"
    req: false
    desc: "`bin` or `permanent`; without it the setting `delete.mode` counts"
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
    "method": "sessions.delete",
    "params": {
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "events": {
        "bytes": 2048,
        "files": 1
      },
      "folder_removed": true,
      "ledger": true,
      "saved_kv": true,
      "session_id": "c1",
      "went": "bin"
    }
  }
errors:
  - code: -32010
    type: "event_log_unreadable"
    when: "The session's event log could not be removed"
  - code: -32005
    type: "no_bin"
    when: "`mode` was `bin` and no Recycle Bin or Trash takes it: nothing was deleted"
---

# sessions.delete

Remove the Engine-owned history and derived state for one conversation. Use this for a deliberate conversation reset, rather than only freeing prompt cache. This is broader than kv.delete and is not an archive/export operation.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `sessions.delete` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `write` |
| MCP facade | Not exposed by the current read-only MCP facade |
| Side effects | Destructive; review the target before calling |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. A successful HTTP status alone does not prove the operation succeeded. See [the common CEP contract](../../README.md).

## How it works

1. Move the folder of a chat that is kept only in files into the bin, or delete its event log from its store
2. Delete ledger and saved KV, forget Chat Map, external-store marker, tool grants and kept context reports
3. Remove what is left of the session folder; return the deletion counters and how it went

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Move the folder of a chat that is kept only in files into the bin, or delete its event log from its store"]
    P0 --> P1["Delete ledger and saved KV, forget Chat Map, external-store marker, tool grants and kept context reports"]
    P1 --> P2["Remove what is left of the session folder; return the deletion counters and how it went"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions Use the same session_id that the client sends as session_id to chat completions. A stream id, note id or title is not a session id. There is no implicit current-session target. |
| `mode` | "bin" \| "permanent" \| null | No | `bin` moves it into the Recycle Bin or Trash of this machine, from where the user can put it back; `permanent` frees the disk at once. Left out: the saved setting `delete.mode` ([`config.set`](../../system/config/config.set.md)), and where no bin takes it, permanently. A chat that is kept in a database or copied into one, and the chat of another person than the user of this machine, never go into the bin. |

Unknown top-level method parameters are rejected. `params._meta` is protocol metadata, not a domain option; approval retries must preserve the same method and domain parameters. Where a parameter is optional, omission follows the method-specific rules above rather than implying a universal zero or empty-string default.

## Request examples

Examples describe contracts, not measured execution. Replace IDs, paths and installed-package names with real values from your Engine. Do not execute write/delete/process examples against valuable data merely to read the documentation.

### 1. Basic request

This request uses the documented selection. Read the result semantics below before acting on it.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "sessions.delete",
  "params": {
    "session_id": "c1"
  }
}
```

### 2. Delete a selected conversation

Obtain this identifier from the conversation you intend to reset. Export important events first; this call has no undo.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "sessions.delete",
  "params": {
    "session_id": "conversation-to-reset"
  }
}
```

## Response and field meanings

result.session_id echoes the target. events.files and events.bytes describe removed event-store data. ledger:true means the ledger deletion step was requested, not a count of ledger records. saved_kv is a BOOLEAN: true if at least one KV file was removed, false otherwise. folder_removed reports whether the folder no longer exists. went is `bin` or `permanent`: what happened to the chat.

The following response is an illustrative shape. IDs, byte counts, timings and array contents depend on the actual request and machine; shortened nested objects are not a second schema or a measured result.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "session_id": "c1",
    "events": {
      "files": 1,
      "bytes": 2048
    },
    "ledger": true,
    "saved_kv": true,
    "folder_removed": true,
    "went": "bin"
  }
}
```

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / typed params | Missing required fields, wrong JSON types or unknown fields | Correct the request against this page; do not retry the same invalid payload |
| `-32002` / principal | Required scope/owner/root authorization is absent | Inspect `error.data.needs`; use an authorized caller or permitted target |
| `-32010` / `event_log_unreadable` | The session's event log could not be removed | Read the error message, correct the backend/filesystem/configuration condition, then retry deliberately |
| `-32005` / `no_bin` | `mode` was `bin` and no Recycle Bin or Trash takes it (a server without a desktop, a thing larger than the bin, a chat in a database or of another person); nothing was deleted | Send `permanent`, or leave `mode` out |

### Invalid-field example

This is deliberately invalid. The extra field must be removed; it is not an alternate feature toggle.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "sessions.delete",
  "params": {
    "session_id": "c1",
    "__unknown_option": true
  }
}
```

The error envelope is `{"jsonrpc":"2.0","id":90,"error":{"code":-32602,"message":"...","data":{"type":"invalid_params", "errors":[...]}}}`. Exact message and field diagnostics are generated by typed deserialization; callers should use codes and structured data, not match a sentence.

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This executes the basic request; edit `params` for a different valid case.

```python
import json
import os
import requests

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.delete",
  "params": {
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
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.delete",
  "params": {
    "session_id": "c1"
  }
};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
const reply = JSON.parse(raw);
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

Deletion is sequential, not a database transaction across all owners. If an early store operation fails, do not assume nothing changed. A missing/empty session can report zero event files and saved_kv:false; absence is not automatically a session_not_found error. This does not remove an independent App-owned copy of messages, or global/workspace notes. A folder that the user puts back from the bin is the chat again, with its messages and files; the saved KV, the Chat Map and the tool grants are not in it. Stop a running conversation yourself before resetting its history.

- [`sessions.export`](sessions.export.md): use its separate documented contract.
- [`kv.delete`](../kv/kv.delete.md): use its separate documented contract.
- [`sessions.events`](sessions.events.md): use its separate documented contract.

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
