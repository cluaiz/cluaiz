---
method: "activity.day"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "The actions of one day, oldest first: model calls, tool steps, files, git commands, agent runs, automation runs, sessions"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "date"
    type: "string | null"
    req: false
    desc: "`yyyy-mm-dd` (UTC); today when left out"
    example: "2026-12-03"
  - name: "kind"
    type: "string | null"
    req: false
    desc: "Only lines of this kind (`model_call`, `tool_call`, `file_change`, `command`, `agent_run`, `automation_run`, …)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only lines of this organisation"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "activity.day",
    "params": {
      "date": "2026-12-03"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "date": "2026-12-03",
      "lines": [
        {
          "agent": "main",
          "input_tokens": 1489,
          "kind": "model_call",
          "model": "qwen3-4b-gguf-Q4_K_M",
          "ms": 1535,
          "org": "org_u_owner",
          "output_tokens": 13,
          "session": "s1",
          "ts": "2026-12-03T10:15:02.000Z",
          "user": "u_owner",
          "where": "local"
        }
      ]
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`date` is not yyyy-mm-dd"
---

# activity.day

Returns the actions of one day (UTC), oldest first: model calls with input and output tokens and time, tool steps, files the steps touched, git commits and pushes, agent runs, sessions deleted. Each line names its session, organisation, user, agent and model; no message text is kept. The owner sees every line; another user sees their own.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `activity.day` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Take `date`, or today (UTC) when it is left out; anything but `yyyy-mm-dd` is refused
2. Read that day's activity lines from the activity store
3. Keep only the caller's own lines unless the caller is the owner, then apply the `org_id` and `kind` filters
4. Return the lines, oldest first

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Take date, or today (UTC) when it is left out; anything but …"]
    P0 --> P1["Read that day's activity lines from the activity store"]
    P1 --> P2["Keep only the caller's own lines unless the caller is the owner, …"]
    P2 --> P3["Return the lines, oldest first"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `date` | string \| null | No | `yyyy-mm-dd` (UTC); today when left out |
| `kind` | string \| null | No | Only lines of this kind (`model_call`, `tool_call`, `file_change`, `command`, `agent_run`, …) |
| `org_id` | string \| null | No | Only lines of this organisation |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "activity.day",
  "params": {
    "date": "2026-12-03"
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
    "date": "2026-12-03",
    "lines": [
      {
        "agent": "main",
        "input_tokens": 1489,
        "kind": "model_call",
        "model": "qwen3-4b-gguf-Q4_K_M",
        "ms": 1535,
        "org": "org_u_owner",
        "output_tokens": 13,
        "session": "s1",
        "ts": "2026-12-03T10:15:02.000Z",
        "user": "u_owner",
        "where": "local"
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | `date` is not yyyy-mm-dd | Fix the value named in the message; the same request fails again |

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
  "method": "activity.day",
  "params": {
    "date": "2026-12-03"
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
  "method": "activity.day",
  "params": {
    "date": "2026-12-03"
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

One day per call (UTC). Lines carry names, counts and times, never message text. A day with no activity returns an empty list.

- [`activity.month`](activity.month.md)
- [`activity.overview`](activity.overview.md)
- [`activity.rebuild`](activity.rebuild.md)

## Implementation reference

- [api/src/cep/methods/activity.rs](../../../../../api/src/cep/methods/activity.rs)
