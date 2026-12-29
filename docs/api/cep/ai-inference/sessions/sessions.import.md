---
method: "sessions.import"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Gives back a session an app keeps itself (storage external), held in RAM only; allowed tools are not taken over"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "events"
    type: "any[]"
    req: true
    desc: "The events of `sessions.export` (or the `memory_events` an app collected)"
    example: []
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.import",
    "params": {
      "events": [],
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "cards": 0,
      "events": 0,
      "session_id": "c1",
      "storage": "external"
    }
  }
errors:
  - code: -32006
    type: "too_large"
    when: "More than 200 000 events"
  - code: -32602
    type: "invalid_params"
    when: "An event does not have the event shape of `sessions.export`"
---

# sessions.import

Make events held by an App available to Engine recall without creating a second permanent history copy. This marks the session as external and replaces the in-memory external log with the supplied event list.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `sessions.import` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `write` |
| MCP facade | Not exposed by the current read-only MCP facade |
| Side effects | Updates the state described below |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. A successful HTTP status alone does not prove the operation succeeded. See [the common CEP contract](../../README.md).

## How it works

1. Reject more than 200000 events and deserialize every event record
2. Mark session_id external and load the events into the RAM event store
3. Invalidate the old Chat Map and rebuild cards from imported events

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Reject more than 200000 events and deserialize every event record"]
    P0 --> P1["Mark session_id external and load the events into the RAM event store"]
    P1 --> P2["Invalidate the old Chat Map and rebuild cards from imported events"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions Use the same session_id that the client sends as session_id to chat completions. A stream id, note id or title is not a session id. |
| `events` | any[] | Yes | The events of `sessions.export` (or the `memory_events` an app collected) Required array in sessions.export event shape; at most 200000 entries. [] is accepted and represents an empty external log. |

Unknown top-level method parameters are rejected. `params._meta` is protocol metadata, not a domain option; approval retries must preserve the same method and domain parameters. Where a parameter is optional, omission follows the method-specific rules above rather than implying a universal zero or empty-string default.

## Request examples

Examples describe contracts, not measured execution. Replace IDs, paths and installed-package names with real values from your Engine. Do not execute write/delete/process examples against valuable data merely to read the documentation.

### 1. Basic request

This request uses the documented selection. Read the result semantics below before acting on it.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "sessions.import",
  "params": {
    "session_id": "c1",
    "events": []
  }
}
```

### 2. Register an empty external session

Valid empty-state example. For a populated session, copy the actual events array returned by sessions.export without removing required event fields.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "sessions.import",
  "params": {
    "session_id": "external-session",
    "events": []
  }
}
```

## Response and field meanings

storage:"external" identifies the storage contract. events is the number loaded; cards is the resulting derived visible-card count. The two counts need not match because tool and internal events are not visible message cards.

The following response is an illustrative shape. IDs, byte counts, timings and array contents depend on the actual request and machine; shortened nested objects are not a second schema or a measured result.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "cards": 0,
    "session_id": "c1",
    "events": 0,
    "storage": "external"
  }
}
```

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / typed params | Missing required fields, wrong JSON types or unknown fields | Correct the request against this page; do not retry the same invalid payload |
| `-32002` / principal | Required scope/owner/root authorization is absent | Inspect `error.data.needs`; use an authorized caller or permitted target |
| `-32006` / `too_large` | More than 200 000 events | Reduce the input to the reported limit |
| `-32602` / `invalid_params` | An event does not have the event shape of `sessions.export` | Correct the option/value combination; install required assets where relevant |

### Invalid-field example

This is deliberately invalid. The extra field must be removed; it is not an alternate feature toggle.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "sessions.import",
  "params": {
    "session_id": "c1",
    "events": [],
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
  "method": "sessions.import",
  "params": {
    "session_id": "c1",
    "events": []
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
  "method": "sessions.import",
  "params": {
    "session_id": "c1",
    "events": []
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

External events live in RAM until restart or replacement. The App must retain its own durable copy and import again when necessary. This is not append/merge: pass the desired complete event sequence. Invalid event fields fail typed event deserialization; fabricated role/text-only objects are not export event records.

- [`sessions.export`](sessions.export.md): use its separate documented contract.
- [`sessions.events`](sessions.events.md): use its separate documented contract.
- [`sessions.index`](sessions.index.md): use its separate documented contract.

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
