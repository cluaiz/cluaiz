---
method: "GET"
path: "/metrics"
group: "System"
category: "system"
summary: "Counters and gauges in the Prometheus text format, when the setting ops.metrics_enabled is on"
params: []
response: |
  # HELP cluaiz_chat_turns_admitted_total Chat turns that got the loaded model
  # TYPE cluaiz_chat_turns_admitted_total counter
  cluaiz_chat_turns_admitted_total 42
errors:
  - status: 401
    type: "unauthenticated"
    when: "API authentication is on and no valid token was sent"
  - status: 404
    type: "not_found"
    when: "The setting `ops.metrics_enabled` is off (the default)"
---

# Metrics (`GET /metrics`)

`GET /metrics` answers in the Prometheus text exposition format (version 0.0.4), as llama.cpp's server
does with `--metrics`. It is off until the owner turns it on:

```json
{ "jsonrpc": "2.0", "id": 1, "method": "config.set", "params": { "section": "ops", "patch": { "metrics_enabled": true } } }
```

It follows the same API authentication as every route except `/health`: with `api_auth.required` on,
send `Authorization: Bearer <key>`.

| Metric | Type | What it counts |
|---|---|---|
| `cluaiz_chat_turns_admitted_total` | counter | Chat turns that got the loaded model since the Engine started |
| `cluaiz_chat_turns_busy_total` | counter | Chat turns answered HTTP 429 `busy` |
| `cluaiz_chat_queued` | gauge | Chat turns waiting for the loaded model now |
| `cluaiz_embedding_texts_total` | counter | Texts the background embedding queue embedded |
| `cluaiz_embedding_errors_total` | counter | Failed embedding batches |
| `cluaiz_embedding_sessions_waiting` | gauge | Sessions the embedding queue has still to read |

A Prometheus scrape configuration:

```yaml
scrape_configs:
  - job_name: cluaiz
    metrics_path: /metrics
    authorization: { credentials: "<api key>" }
    static_configs: [{ targets: ["127.0.0.1:8000"] }]
```
