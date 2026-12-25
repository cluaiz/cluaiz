---
method: "automations.save"
transport: "POST /v1/cep"
category: "automation"
category_title: "Automation"
group: "automations"
summary: "Saves a new automation, or replaces one; asks the owner to confirm the permissions it needs"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: true
idempotent: false
params:
  - name: "enable"
    type: "boolean | null"
    req: false
    desc: "Turn its triggers on after saving (default true)"
    example: true
  - name: "automation"
    type: "object | null"
    req: false
    desc: "The automation as JSON. Send `automation`, or `text` with `format`"
    example: {"automation": "cluaiz.automation/1", "name": "weekly-issues", "on": [{"schedule": "0 18 * * 5"}], "steps": [{"id": "closed", "tool": "mcp:github/list_issues", "with": {"repo": "my/repo", "state": "closed", "closed_in_last_days": 7}}, {"id": "report", "ask": "Write a short weekly report of these closed issues.", "with": {"issues": "${{ steps.closed.output }}"}}, {"tool": "mcp:notify/send", "with": {"text": "${{ steps.report.output }}"}}]}
  - name: "format"
    type: "\"json\" | \"yaml\" | null"
    req: false
    desc: "The format of `text`; required with `text`"
    example: null
  - name: "overwrite"
    type: "boolean | null"
    req: false
    desc: "Replace an automation of the same name (asks for approval); default false"
    example: false
  - name: "permissions_confirmed"
    type: "boolean | null"
    req: false
    desc: "The owner accepted `permissions_needed` from the last answer"
    example: true
  - name: "folders_lead_to"
    type: "object | null"
    req: false
    desc: "The places of folders that are links, as `folders_lead_to` of the last answer gave them: the owner saw them"
    example: null
  - name: "text"
    type: "string | null"
    req: false
    desc: "The automation as JSON or YAML text (comments in YAML are kept on save)"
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
    "method": "automations.save",
    "params": {
      "automation": {
        "automation": "cluaiz.automation/1",
        "name": "weekly-issues",
        "on": [
          {
            "schedule": "0 18 * * 5"
          }
        ],
        "steps": [
          {
            "id": "closed",
            "tool": "mcp:github/list_issues",
            "with": {
              "repo": "my/repo",
              "state": "closed",
              "closed_in_last_days": 7
            }
          },
          {
            "id": "report",
            "ask": "Write a short weekly report of these closed issues.",
            "with": {
              "issues": "${{ steps.closed.output }}"
            }
          },
          {
            "tool": "mcp:notify/send",
            "with": {
              "text": "${{ steps.report.output }}"
            }
          }
        ]
      },
      "project": "~/work/reports"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "automation": {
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
      "permissions": {
        "tools": [
          "mcp:github/list_issues",
          "mcp:notify/send"
        ],
        "models": [
          "*"
        ],
        "scopes": [
          "read"
        ]
      },
      "problems": []
    }
  }
errors:
  - code: -32602
    type: "invalid_automation"
    when: "The automation has errors; `data.problems` lists them (see Validation)"
  - code: -32005
    type: "permissions_unconfirmed"
    when: "The automation needs permissions that are not confirmed; `data.permissions_needed` and `data.permissions_missing` list them"
  - code: -32005
    type: "automation_exists"
    when: "An automation of this name exists in the current project"
  - code: -32003
    type: "approval_required"
    when: "Replacing a file needs the owner's approval"
  - code: -32006
    type: "too_large"
    when: "The text is over 1 MB"
---

# automations.save

Writes an automation file into the current project's `.agents/automations/` (the default workspace `~/.cluaiz/workspace` when no project is chosen), after the checks of `automations.validate`. When the automation uses more than its `permissions` list (or has none), the first call answers `permissions_unconfirmed` with the list; the caller shows it to the owner and calls again with `permissions_confirmed: true`, and the list is written into the file.

The places the folders lead to are kept with the owner's yes ([where a folder leads](../permissions.md#where-a-folder-leads)). The answer is `permissions_unconfirmed` too when one of them leads to another place than then, or when no place was kept.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `automations.save` |
| Execution | Synchronous: the result is in the JSON-RPC `result` |
| Required scope | `write`; owner principal required |
| MCP facade | Not exposed to MCP clients |
| Called from an automation (`call` step) | No (`not_callable`) |
| Side effects | Deletes or replaces files; asks for approval |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; method errors are JSON-RPC error objects with HTTP 200. See [the common CEP contract](../../api/cep/README.md).

## How it works

1. Validate as `automations.validate`; errors refuse the save
2. Compare used permissions with the automation's own, and the places of its folders with the confirmed ones; when something is not confirmed, answer `permissions_unconfirmed`
3. An automation of that name exists: without `overwrite`, answer `automation_exists`; with it, ask for approval
4. Write the file in the format given (YAML text as sent, comments kept)
5. Enable its triggers unless `enable` is false

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Validate as automations.validate; errors refuse the save"]
    P0 --> P1["Compare used permissions with the automation's own, and the places of its folders with the confirmed ones; when something is not confirmed, answer permissions_unconfirmed"]
    P1 --> P2["An automation of that name exists: without overwrite, answer automation_exists; with it, ask for approval"]
    P2 --> P3["Write the file in the format given (YAML text as sent, comments kept)"]
    P3 --> P4["Enable its triggers unless enable is false"]
    P4 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `automation` | object \| null | No | The automation as JSON. Send `automation`, or `text` with `format` |
| `text` | string \| null | No | The automation as JSON or YAML text (comments in YAML are kept on save) |
| `format` | "json" \| "yaml" \| null | No | The format of `text`; required with `text` |
| `overwrite` | boolean \| null | No | Replace an automation of the same name (asks for approval); default false |
| `permissions_confirmed` | boolean \| null | No | The owner accepted `permissions_needed` from the last answer |
| `folders_lead_to` | object \| null | No | The places of folders that are links, as `folders_lead_to` of the last answer gave them: the owner saw them |
| `enable` | boolean \| null | No | Turn its triggers on after saving (default true) |
| `project` | string \| null | No | The project, by its id from `projects.list` (default the current folder); an unknown id is `project_not_found` |

Unknown parameters are rejected (`-32602`). `params._meta` is protocol metadata (such as an approval id), not an option of this method.

## Request examples

Examples describe the contract. Replace names, ids and paths with your own.

### 1. First save

Usually answers `permissions_unconfirmed` with the list to show.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "automations.save",
  "params": {
    "automation": {
      "automation": "cluaiz.automation/1",
      "name": "weekly-issues",
      "on": [
        {
          "schedule": "0 18 * * 5"
        }
      ],
      "steps": [
        {
          "id": "closed",
          "tool": "mcp:github/list_issues",
          "with": {
            "repo": "my/repo",
            "state": "closed",
            "closed_in_last_days": 7
          }
        },
        {
          "id": "report",
          "ask": "Write a short weekly report of these closed issues.",
          "with": {
            "issues": "${{ steps.closed.output }}"
          }
        },
        {
          "tool": "mcp:notify/send",
          "with": {
            "text": "${{ steps.report.output }}"
          }
        }
      ]
    },
    "project": "~/work/reports"
  }
}
```

### 2. Save with confirmed permissions

The list is written into the file.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "automations.save",
  "params": {
    "automation": {
      "automation": "cluaiz.automation/1",
      "name": "weekly-issues",
      "on": [
        {
          "schedule": "0 18 * * 5"
        }
      ],
      "steps": [
        {
          "id": "closed",
          "tool": "mcp:github/list_issues",
          "with": {
            "repo": "my/repo",
            "state": "closed",
            "closed_in_last_days": 7
          }
        },
        {
          "id": "report",
          "ask": "Write a short weekly report of these closed issues.",
          "with": {
            "issues": "${{ steps.closed.output }}"
          }
        },
        {
          "tool": "mcp:notify/send",
          "with": {
            "text": "${{ steps.report.output }}"
          }
        }
      ]
    },
    "project": "~/work/reports",
    "permissions_confirmed": true
  }
}
```

### 3. Replace an automation, keep it off

Asks for approval because it replaces a file.

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "automations.save",
  "params": {
    "text": "…",
    "format": "yaml",
    "overwrite": true,
    "enable": false,
    "permissions_confirmed": true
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
    "automation": {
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
    "permissions": {
      "tools": [
        "mcp:github/list_issues",
        "mcp:notify/send"
      ],
      "models": [
        "*"
      ],
      "scopes": [
        "read"
      ]
    },
    "problems": []
  }
}
```

| Field | Meaning |
|---|---|
| `automation` | The saved automation's summary (as in `automations.list`) |
| `permissions` | The permissions now in the file |
| `problems` | Warnings (errors refuse the save) |

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing or wrong token while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | Missing required fields, wrong types or unknown fields | Correct the request; do not retry it unchanged |
| `-32002` / `forbidden` | The caller lacks the scope, owner role or roots; `data.needs` says which | Use an authorized caller |
| `-32602` / `invalid_automation` | The automation has errors; `data.problems` lists them (see Validation) | Fix each problem at its `path`; `automations.validate` checks without saving |
| `-32005` / `permissions_unconfirmed` | The automation needs permissions that are not confirmed; `data.permissions_needed` and `data.permissions_missing` list them | Show them to the owner; call again with `permissions_confirmed: true`. A folder that leads elsewhere: `data.folders_lead_to` has the folder as written and its place, and the message says both. Send it back unchanged with the yes |
| `-32005` / `automation_exists` | An automation of this name exists in the current project | Send `overwrite: true`, or another `name` |
| `-32003` / `approval_required` | Replacing a file needs the owner's approval | Approve, then retry with `params._meta.approval` |
| `-32006` / `too_large` | The text is over 1 MB | Split the automation |

### Invalid-field example

Deliberately invalid: the extra field must be removed.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "automations.save",
  "params": {
    "automation": {
      "automation": "cluaiz.automation/1",
      "name": "weekly-issues",
      "on": [
        {
          "schedule": "0 18 * * 5"
        }
      ],
      "steps": [
        {
          "id": "closed",
          "tool": "mcp:github/list_issues",
          "with": {
            "repo": "my/repo",
            "state": "closed",
            "closed_in_last_days": 7
          }
        },
        {
          "id": "report",
          "ask": "Write a short weekly report of these closed issues.",
          "with": {
            "issues": "${{ steps.closed.output }}"
          }
        },
        {
          "tool": "mcp:notify/send",
          "with": {
            "text": "${{ steps.report.output }}"
          }
        }
      ]
    },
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
  "method": "automations.save",
  "params": {
    "automation": {
      "automation": "cluaiz.automation/1",
      "name": "weekly-issues",
      "on": [
        {
          "schedule": "0 18 * * 5"
        }
      ],
      "steps": [
        {
          "id": "closed",
          "tool": "mcp:github/list_issues",
          "with": {
            "repo": "my/repo",
            "state": "closed",
            "closed_in_last_days": 7
          }
        },
        {
          "id": "report",
          "ask": "Write a short weekly report of these closed issues.",
          "with": {
            "issues": "${{ steps.closed.output }}"
          }
        },
        {
          "tool": "mcp:notify/send",
          "with": {
            "text": "${{ steps.report.output }}"
          }
        }
      ]
    },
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
  "method": "automations.save",
  "params": {
    "automation": {
      "automation": "cluaiz.automation/1",
      "name": "weekly-issues",
      "on": [
        {
          "schedule": "0 18 * * 5"
        }
      ],
      "steps": [
        {
          "id": "closed",
          "tool": "mcp:github/list_issues",
          "with": {
            "repo": "my/repo",
            "state": "closed",
            "closed_in_last_days": 7
          }
        },
        {
          "id": "report",
          "ask": "Write a short weekly report of these closed issues.",
          "with": {
            "issues": "${{ steps.closed.output }}"
          }
        },
        {
          "tool": "mcp:notify/send",
          "with": {
            "text": "${{ steps.report.output }}"
          }
        }
      ]
    },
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

Owner only, never from MCP or from an automation. Saving does not run the automation. A project automation written by someone else (in the project folder) is not enabled until its permissions are confirmed here.

- [`automations.validate`](automations.validate.md): the same checks without saving
- [`automations.enable`](automations.enable.md): turn triggers on later
- [`automations.get`](automations.get.md): read it back
- [Automation](../README.md)

## Implementation reference

- Code: `automation/host/src/methods/files.rs` (the method) and `automation/core` (the format, checks and runner).
