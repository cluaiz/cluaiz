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
