---
method: "activity.month"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "Totals of one month: actions by kind, tokens and time per model, agent, automation, tool, organisation, user and project, lines of code, commits and pushes"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params:
  - name: "month"
    type: "string | null"
    req: false
    desc: "`yyyy-mm` (UTC); this month when left out"
    example: "2026-12"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "activity.month",
    "params": {
      "month": "2026-12"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "month": "2026-12",
      "totals": {
        "actions": 42,
        "commits": 2,
        "input_tokens": 51200,
        "kinds": {
          "model_call": 20,
          "tool_call": 18
        },
        "lines_added": 0,
        "models": {
          "qwen3-4b-gguf-Q4_K_M": {
            "actions": 20,
            "input_tokens": 51200,
            "ms": 64000,
            "output_tokens": 3100
          }
        },
        "output_tokens": 3100,
        "pushes": 1
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`month` is not yyyy-mm"
---

# activity.month

Returns one month's totals: actions by kind; tokens, time and counts per model, agent, tool, organisation, user and project; lines of code; commits and pushes. The totals are kept in `memory/activity/<yyyy-mm>/month.json` and updated with each action.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `activity.month` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read`; owner only |
| MCP | Not offered through MCP |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Take `month`, or this month (UTC); anything but `yyyy-mm` is refused
2. Read that month's totals file
3. Return the totals by kind, model, agent, tool, organisation, user and project

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Take month, or this month (UTC); anything but yyyy-mm is refused"]
    P0 --> P1["Read that month's totals file"]
    P1 --> P2["Return the totals by kind, model, agent, tool, organisation, user …"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `month` | string \| null | No | `yyyy-mm` (UTC); this month when left out |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "activity.month",
  "params": {
    "month": "2026-12"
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
    "month": "2026-12",
    "totals": {
      "actions": 42,
      "commits": 2,
      "input_tokens": 51200,
      "kinds": {
        "model_call": 20,
        "tool_call": 18
      },
      "lines_added": 0,
      "models": {
        "qwen3-4b-gguf-Q4_K_M": {
          "actions": 20,
          "input_tokens": 51200,
          "ms": 64000,
          "output_tokens": 3100
        }
      },
      "output_tokens": 3100,
      "pushes": 1
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32602` / `invalid_params` | `month` is not yyyy-mm | Fix the value named in the message; the same request fails again |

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
  "method": "activity.month",
  "params": {
    "month": "2026-12"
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
  "method": "activity.month",
  "params": {
    "month": "2026-12"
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

Owner only. The totals are kept per month as lines are written; `activity.rebuild` makes them again from the day files.

- [`activity.day`](activity.day.md)
- [`activity.overview`](activity.overview.md)
- [`activity.rebuild`](activity.rebuild.md)

## Implementation reference

- [api/src/cep/methods/activity.rs](../../../../../api/src/cep/methods/activity.rs)
