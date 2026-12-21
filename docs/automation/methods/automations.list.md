---
method: "automations.list"
transport: "POST /v1/cep"
category: "automation"
category_title: "Automation"
group: "automations"
summary: "The automations of a project, with their state and last run"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "enabled"
    type: "boolean | null"
    req: false
    desc: "Only enabled, or only disabled automations"
    example: null
  - name: "query"
    type: "string | null"
    req: false
    desc: "Words matched against names and descriptions"
    example: null
  - name: "tag"
    type: "string | null"
    req: false
    desc: "Only automations with this `meta.tags` entry"
    example: null
  - name: "project"
    type: "string | null"
    req: false
    desc: "The project, by its id from `projects.list` (default the current folder)"
    example: "cluaiz-brand-6a0a31"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "automations.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "automations": [
        {
          "name": "weekly-issues",
          "project": "~/work/reports",
          "path": "~/work/reports/.agents/automations/weekly-issues.yaml",
          "format": "yaml",
          "description": "Every Friday evening, a short report of the issues closed this week.",
          "enabled": true,
          "triggers": [
            {
              "id": "schedule_0",
              "kind": "schedule",
              "status": "active",
              "next_at": "2026-11-13T18:00:00+05:30"
            }
          ],
          "hash": "sha256:4b1e9c…",
          "updated_at": "2026-11-10T17:40:02+05:30",
          "last_run": {
            "run_id": "run_8f2c51d0",
            "status": "succeeded",
            "finished_at": "2026-11-06T18:00:41+05:30"
          },
          "warnings": 0,
          "tags": [
            "github",
            "reports"
          ]
        },
        {
          "name": "broken-automation",
          "project": "~/work/reports",
          "path": "/project/.agents/automations/broken.json",
          "format": "json",
          "enabled": false,
          "problems": [
            {
              "severity": "error",
              "code": "parse_error",
              "path": "",
              "line": 7,
              "column": 3,
              "message": "expected `,` or `}`"
            }
          ]
        }
      ]
    }
  }
errors: []
---

# automations.list

Lists saved automations. Each entry is a summary: where the file is, whether it is enabled, its triggers, its last run and how many warnings it has.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `automations.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` |
| Required scope | `read` |
| MCP facade | Listed for MCP clients (read-only) |
| Called from an automation (`call` step) | Yes |
| Side effects | None (read-only) |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; method errors are JSON-RPC error objects with HTTP 200. See [the common CEP contract](../../api/cep/README.md).

## How it works

1. Read `.agents/automations/` of the project (`project`, or the current folder)
2. Parse each file; a file that does not parse is listed with `problems`
3. Filter and sort by name

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Read .agents/automations/ of the project"]
    P0 --> P1["Parse each file; a file that does not parse is listed with problems"]
    P1 --> P2["Filter and sort by name"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `query` | string \| null | No | Words matched against names and descriptions |
| `enabled` | boolean \| null | No | Only enabled, or only disabled automations |
| `tag` | string \| null | No | Only automations with this `meta.tags` entry |
| `project` | string \| null | No | The project, by its id from `projects.list` (default the current folder); an unknown id is `project_not_found` |

Unknown parameters are rejected (`-32602`). `params._meta` is protocol metadata (such as an approval id), not an option of this method.

## Request examples

Examples describe the contract. Replace names, ids and paths with your own.

### 1. Every automation

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "automations.list",
  "params": {}
}
```

### 2. Enabled automations of one project

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "automations.list",
  "params": {
    "project": "reports-1a2b3c",
    "enabled": true
  }
}
```

### 3. By tag

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "automations.list",
  "params": {
    "tag": "reports"
  }
}
```

## Response and field meanings

An illustrative answer; ids, times and contents will differ:

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "automations": [
      {
        "name": "weekly-issues",
        "project": "~/work/reports",
        "path": "~/work/reports/.agents/automations/weekly-issues.yaml",
        "format": "yaml",
        "description": "Every Friday evening, a short report of the issues closed this week.",
        "enabled": true,
        "triggers": [
          {
            "id": "schedule_0",
            "kind": "schedule",
            "status": "active",
            "next_at": "2026-11-13T18:00:00+05:30"
          }
        ],
        "hash": "sha256:4b1e9c…",
        "updated_at": "2026-11-10T17:40:02+05:30",
        "last_run": {
          "run_id": "run_8f2c51d0",
          "status": "succeeded",
          "finished_at": "2026-11-06T18:00:41+05:30"
        },
        "warnings": 0,
        "tags": [
          "github",
          "reports"
        ]
      },
      {
        "name": "broken-automation",
        "project": "~/work/reports",
        "path": "/project/.agents/automations/broken.json",
        "format": "json",
        "enabled": false,
        "problems": [
          {
            "severity": "error",
            "code": "parse_error",
            "path": "",
            "line": 7,
            "column": 3,
            "message": "expected `,` or `}`"
          }
        ]
      }
    ]
  }
}
```

| Field | Meaning |
|---|---|
| `automations[].name`, `project`, `path`, `format` | Which file |
| `automations[].description`, `tags` | From the file |
| `automations[].enabled` | Whether its triggers are on |
| `automations[].triggers[]` | `id`, `kind`, `status`, `next_at` |
| `automations[].hash`, `updated_at` | The file's hash and time |
| `automations[].last_run` | `run_id`, `status`, `finished_at`, or `null` |
| `automations[].warnings` | Number of warnings |
| `automations[].problems` | Only for a file with errors: why it cannot run |

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing or wrong token while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | Missing required fields, wrong types or unknown fields | Correct the request; do not retry it unchanged |
| `-32002` / `forbidden` | The caller lacks the scope, owner role or roots; `data.needs` says which | Use an authorized caller |

### Invalid-field example

Deliberately invalid: the extra field must be removed.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "automations.list",
  "params": {
    "__unknown_option": true
  }
}
```

The answer is `{"jsonrpc":"2.0","id":90,"error":{"code":-32602,"message":"...","data":{"type":"invalid_params","errors":[...]}}}`. Use the code and `data`, not the message text.

## cURL

Save one request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

```python
import json
import os
import requests

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "automations.list",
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
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "automations.list",
  "params": {}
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

Read-only. Files with errors are listed (not hidden), so they can be fixed.

- [`automations.get`](automations.get.md): one automation in full
- [`automations.runs`](automations.runs.md): runs of an automation
- [Automation](../README.md)

## Implementation reference

- Code: `automation/host/src/methods/files.rs` (the method) and `automation/core` (the format, checks and runner).
