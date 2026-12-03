---
method: "activity.month"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "activity"
summary: "Totals of one month: actions by kind, tokens and time per model, agent, tool, organisation, user and project, lines of code, commits and pushes"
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
