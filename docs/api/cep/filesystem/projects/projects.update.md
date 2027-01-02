---
method: "projects.update"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Renames a project, changes the app's fields or who may open it; names the revision it read"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields, replaced whole; null clears them; leave out to keep them"
    example: null
  - name: "id"
    type: "string"
    req: true
    desc: "The project's id"
    example: "prj_9d41f0a7c3be2586"
  - name: "members"
    type: "array | null"
    req: false
    desc: "The user ids it is opened to with `members`, replaced whole; only users of its organisation. A team gets it with `orgs.update_team`"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "New name; its folder stays"
    example: "Yearly report"
  - name: "revision"
    type: "integer"
    req: true
    desc: "The revision the caller read; a change to a newer project is refused"
    example: 1
  - name: "share"
    type: "string | null"
    req: false
    desc: "Who may open it besides its owner and the admins of its organisation: `owner` (nobody, the default), `members` (those in `members`) or `org` (everybody in the organisation)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.update",
    "params": {
      "id": "prj_9d41f0a7c3be2586",
      "name": "Yearly report",
      "revision": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "prj_9d41f0a7c3be2586",
      "name": "Yearly report",
      "revision": 2
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
  - code: -32005
    type: "stale_revision"
    when: "The project changed since it was read"
  - code: -32002
    type: "forbidden"
    when: "The caller only reads the project (`data.needs: \"write\"`), or is neither its owner nor an admin and names `share` or `members` (`org_admin`)"
---

# projects.update

Renames a project or replaces the app's fields (`app`). `revision` must be the revision the caller read; a change to a project that changed since is refused with `stale_revision`. Renaming a dedicated project renames its folder; chats name the project by id and keep working. A new project is closed: only its owner and the owner and admins of its organisation open it. They open it to others with `share`: `members` for the people in `members`, `org` for the whole organisation. Those people may change the name and the app's fields, a viewer may not (`forbidden`); who may open it, they do not change. Who leaves the organisation loses the project at once. For everybody else it does not exist.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.update` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the project; refuse when `revision` is not the one saved (`stale_revision`)
2. Change the name and the app's fields that were sent
3. Return the project with the next revision

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the project; refuse when revision is not the one saved …"]
    P0 --> P1["Change the name and the app's fields that were sent"]
    P1 --> P2["Return the project with the next revision"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `app` | any | No | The app's own fields, replaced whole; null clears them; leave out to keep them |
| `id` | string | Yes | The project's id |
| `members` | array \| null | No | The user ids it is opened to with `members`, replaced whole; only users of its organisation. A team gets it with `orgs.update_team` |
| `name` | string \| null | No | New name; its folder stays |
| `revision` | integer | Yes | The revision the caller read; a change to a newer project is refused |
| `share` | string \| null | No | Who may open it besides its owner and the admins of its organisation: `owner` (nobody, the default), `members` (those in `members`) or `org` (everybody in the organisation) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "projects.update",
  "params": {
    "id": "prj_9d41f0a7c3be2586",
    "name": "Yearly report",
    "revision": 1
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
    "id": "prj_9d41f0a7c3be2586",
    "name": "Yearly report",
    "revision": 2
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `project_not_found` | No project with this id | Check the id (list the items first); it may have been removed |
| `-32005` / `stale_revision` | The project changed since it was read | Read the current state, then decide; do not retry in a loop |
| `-32002` / `forbidden` | The caller only reads the project (`data.needs: "write"`), or is neither its owner nor an admin and names `share` or `members` (`org_admin`) | Call as the owner of the project, or as an admin of its organisation |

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
  "method": "projects.update",
  "params": {
    "id": "prj_9d41f0a7c3be2586",
    "name": "Yearly report",
    "revision": 1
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
  "method": "projects.update",
  "params": {
    "id": "prj_9d41f0a7c3be2586",
    "name": "Yearly report",
    "revision": 1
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

Read the project first (`projects.get`) and send its `revision`, so two editors never overwrite each other.

- [`projects.create`](projects.create.md)
- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.link`](projects.link.md)
- [`projects.list`](projects.list.md)
- [`projects.open`](projects.open.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.unlink`](projects.unlink.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
