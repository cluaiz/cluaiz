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
