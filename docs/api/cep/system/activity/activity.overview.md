---
method: "activity.overview"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "All-time totals, the same fields as a month"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "activity.overview",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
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
errors: []
---

# activity.overview

Returns the all-time totals, the same fields as `activity.month`, from `memory/activity/overview.json`.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `activity.overview` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read`; owner only |
| MCP | Not offered through MCP |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the all-time totals file
2. Return the same fields a month has

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the all-time totals file"]
    P0 --> P1["Return the same fields a month has"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "activity.overview",
  "params": {}
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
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
  "method": "activity.overview",
  "params": {}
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
  "method": "activity.overview",
  "params": {}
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

Owner only. Kept up to date as lines are written; `activity.rebuild` makes it again from the day files.

- [`activity.day`](activity.day.md)
- [`activity.month`](activity.month.md)
- [`activity.rebuild`](activity.rebuild.md)

## Implementation reference

- [api/src/cep/methods/activity.rs](../../../../../api/src/cep/methods/activity.rs)
