---
method: "usage.get"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "usage"
summary: "Model use in a range of days: requests, input and output tokens and time per user and model, from the activity lines; as JSON rows or CSV. The owner sees every user; another user only their own rows"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "format"
    type: "string | null"
    req: false
    desc: "`json` (default) or `csv`"
    example: null
  - name: "from"
    type: "string"
    req: true
    desc: "First day, `yyyy-mm-dd` (UTC)"
    example: "2026-12-01"
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only this organisation"
    example: "org_u_owner"
  - name: "to"
    type: "string"
    req: true
    desc: "Last day, `yyyy-mm-dd` (UTC), included; at most `ops.usage_max_days` after `from`"
    example: "2026-12-31"
  - name: "user"
    type: "string | null"
    req: false
    desc: "Only this user (a user other than the owner always gets only their own rows)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "usage.get",
    "params": {
      "from": "2026-12-01",
      "org_id": "org_u_owner",
      "to": "2026-12-31"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "from": "2026-12-01",
      "rows": [
        {
          "input_tokens": 51200,
          "model": "qwen3-4b-gguf-Q4_K_M",
          "ms": 64000,
          "output_tokens": 3100,
          "requests": 20,
          "user": "u_owner"
        }
      ],
      "to": "2026-12-31"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "A day is not yyyy-mm-dd, `to` is before `from`, the range is longer than `ops.usage_max_days`, or `format` is unknown"
---

# usage.get

Reads the activity lines of each day in the range and adds up the `model_call` lines per user and model: `requests` (model calls), `input_tokens`, `output_tokens` and `ms` (time). Rows are sorted by user, then model. With `format: "csv"` the same rows come back as one CSV text (`csv`) with the header `user,model,requests,input_tokens,output_tokens,ms`.

## Who sees what

The owner sees every user and may filter by `user` and `org_id`. Another caller always gets only their own rows; their `user` value is replaced by themselves.

## Limits

The range is at most `ops.usage_max_days` days (default 366; `config.set` section `ops`). Days are UTC. A day with no activity file adds nothing.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32602` / `invalid_params` | A day is not `yyyy-mm-dd`, `to` is before `from`, the range is too long, or `format` is unknown | Correct the request |

## Implementation reference

- [api/src/cep/methods/activity.rs](../../../../../api/src/cep/methods/activity.rs)
- [agents/src/memory/activity.rs](../../../../../agents/src/memory/activity.rs) (`usage`)

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `usage.get` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse days that are not `yyyy-mm-dd`, a `to` before `from`, a range longer than `ops.usage_max_days`, or an unknown `format`
2. Limit another user to their own rows; the owner may pick `user`
3. Add up the activity lines of the range per user and model
4. Return the rows as JSON, or as CSV text with `format: "csv"`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse days that are not yyyy-mm-dd, a to before from, a range …"]
    P0 --> P1["Limit another user to their own rows; the owner may pick user"]
    P1 --> P2["Add up the activity lines of the range per user and model"]
    P2 --> P3["Return the rows as JSON, or as CSV text with format: 'csv'"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `format` | string \| null | No | `json` (default) or `csv` |
| `from` | string | Yes | First day, `yyyy-mm-dd` (UTC) |
| `org_id` | string \| null | No | Only this organisation |
| `to` | string | Yes | Last day, `yyyy-mm-dd` (UTC), included; at most `ops.usage_max_days` after `from` |
| `user` | string \| null | No | Only this user (a user other than the owner always gets only their own rows) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "usage.get",
  "params": {
    "from": "2026-12-01",
    "org_id": "org_u_owner",
    "to": "2026-12-31"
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
    "from": "2026-12-01",
    "rows": [
      {
        "input_tokens": 51200,
        "model": "qwen3-4b-gguf-Q4_K_M",
        "ms": 64000,
        "output_tokens": 3100,
        "requests": 20,
        "user": "u_owner"
      }
    ],
    "to": "2026-12-31"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | A day is not yyyy-mm-dd, `to` is before `from`, the range is longer than `ops.usage_max_days`, or `format` is unknown | Fix the value named in the message; the same request fails again |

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
  "method": "usage.get",
  "params": {
    "from": "2026-12-01",
    "org_id": "org_u_owner",
    "to": "2026-12-31"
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
  "method": "usage.get",
  "params": {
    "from": "2026-12-01",
    "org_id": "org_u_owner",
    "to": "2026-12-31"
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

Read only. Counts come from the activity lines, so they cover model calls the Engine made.


## Implementation reference

- [api/src/cep/methods/activity.rs](../../../../../api/src/cep/methods/activity.rs)
