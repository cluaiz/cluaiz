---
method: "automations.delete"
transport: "POST /v1/cep"
category: "automation"
category_title: "Automation"
group: "automations"
summary: "Removes an automation file, and its runs unless kept"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: true
idempotent: false
params:
  - name: "cancel_runs"
    type: "boolean | null"
    req: false
    desc: "Cancel runs in progress first (default false)"
    example: false
  - name: "keep_runs"
    type: "boolean | null"
    req: false
    desc: "Keep the run records (default false)"
    example: false
  - name: "mode"
    type: "\"bin\" | \"permanent\" | null"
    req: false
    desc: "`bin` or `permanent`: how the file goes; without it the setting `delete.mode` counts. The runs always go permanently"
    example: null
  - name: "name"
    type: "string"
    req: true
    desc: "The automation's name"
    example: "weekly-issues"
  - name: "project"
    type: "string | null"
    req: false
    desc: "The project, by its id from `projects.list` (default the current folder)"
    example: "cluaiz-brand-6a0a31"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "automations.delete",
    "params": {
      "name": "water-reminder",
      "project": "~/work/reports"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "removed": "water-reminder",
      "project": "~/work/reports",
      "runs_removed": 12,
      "runs_cancelled": 0
    }
  }
errors:
  - code: -32004
    type: "automation_not_found"
    when: "No automation with this name in the current project"
  - code: -32005
    type: "automation_running"
    when: "Runs are going; `data.runs` lists them"
  - code: -32003
    type: "approval_required"
    when: "Deleting a file needs the owner's approval"
---

# automations.delete

Deletes an automation file after the owner's approval, into the bin of the system or permanently. Its triggers stop at once. Its run records are removed too, unless `keep_runs` is true. An automation with a run in progress is not removed unless `cancel_runs` is true.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `automations.delete` |
| Execution | Synchronous: the result is in the JSON-RPC `result` |
| Required scope | `write`; owner principal required |
| MCP facade | Not exposed to MCP clients |
| Called from an automation (`call` step) | No (`not_callable`) |
| Side effects | Deletes or replaces files; asks for approval |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; method errors are JSON-RPC error objects with HTTP 200. See [the common CEP contract](../../api/cep/README.md).

## How it works

1. Find the automation
2. Refuse when runs are going and `cancel_runs` is not set
3. Ask for approval (it deletes a file)
4. Stop triggers, cancel runs if asked, delete the file and (unless kept) its runs

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Find the automation"]
    P0 --> P1["Refuse when runs are going and cancel_runs is not set"]
    P1 --> P2["Ask for approval (it deletes a file)"]
    P2 --> P3["Stop triggers, cancel runs if asked, delete the file and (unless kept) its runs"]
    P3 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | The automation's name |
| `keep_runs` | boolean \| null | No | Keep the run records (default false) |
| `cancel_runs` | boolean \| null | No | Cancel runs in progress first (default false) |
| `project` | string \| null | No | The project, by its id from `projects.list` (default the current folder); an unknown id is `project_not_found` |
| `mode` | "bin" \| "permanent" \| null | No | `bin` moves it into the Recycle Bin or Trash of this machine, from where the user can put it back; `permanent` frees the disk at once. Left out: the saved setting `delete.mode` ([`config.set`](../../api/cep/system/config/config.set.md)), and where no bin takes it, permanently. It names how the file goes: runs and state always go permanently. Automations that are kept in a database, and those in the project of another person than the user of this machine, never go into the bin. |

Unknown parameters are rejected (`-32602`). `params._meta` is protocol metadata (such as an approval id), not an option of this method.

## Request examples

Examples describe the contract. Replace names, ids and paths with your own.

### 1. Remove an automation

Asks for approval.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "automations.delete",
  "params": {
    "name": "water-reminder",
    "project": "~/work/reports"
  }
}
```

### 2. Remove, keep its history

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "automations.delete",
  "params": {
    "name": "weekly-issues",
    "project": "~/work/reports",
    "keep_runs": true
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
    "removed": "water-reminder",
    "project": "~/work/reports",
    "runs_removed": 12,
    "runs_cancelled": 0,
    "went": "bin"
  }
}
```

| Field | Meaning |
|---|---|
| `removed`, `project` | The automation removed, and its project |
| `runs_removed` | Run records deleted |
| `runs_cancelled` | Runs cancelled first |
| `went` | `bin` or `permanent`: what happened to the file |

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing or wrong token while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | Missing required fields, wrong types or unknown fields | Correct the request; do not retry it unchanged |
| `-32002` / `forbidden` | The caller lacks the scope, owner role or roots; `data.needs` says which | Use an authorized caller |
| `-32004` / `automation_not_found` | No automation with this name in the current project | List automations with `automations.list`; check the current project (`workspace.get`) |
| `-32005` / `automation_running` | Runs are going; `data.runs` lists them | Wait, cancel them, or send `cancel_runs: true` |
| `-32003` / `approval_required` | Deleting a file needs the owner's approval | Approve, then retry with `params._meta.approval` |
| `-32005` / `no_bin` | `mode` was `bin` and no Recycle Bin or Trash takes it (a server without a desktop, a thing larger than the bin, automations in a database or of another person); nothing was deleted | Send `permanent`, or leave `mode` out |

### Invalid-field example

Deliberately invalid: the extra field must be removed.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "automations.delete",
  "params": {
    "name": "water-reminder",
    "project": "~/work/reports",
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
  "method": "automations.delete",
  "params": {
    "name": "water-reminder",
    "project": "~/work/reports"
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

Use an owner token only in a trusted client.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "automations.delete",
  "params": {
    "name": "water-reminder",
    "project": "~/work/reports"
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

Owner only. From then on, a `run` step of another automation that names this one fails with `not_found`.

A file that the user puts back from the bin is the automation again; it is off until it is enabled.

- [`automations.disable`](automations.disable.md): stop triggers without deleting
- [Automation](../README.md)

## Implementation reference

- Code: `automation/host/src/methods/files.rs` (the method) and `automation/core` (the format, checks and runner).
