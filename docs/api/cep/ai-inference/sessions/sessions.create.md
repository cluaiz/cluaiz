---
method: "sessions.create"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Makes a new session with an id from the Engine (`<where it is made>_<date>_<time>_<4 random>`: `s`, `ps` in a project, `as` with the Assistant, and `os`, `ops`, `ots` of a team, `oas` in an organisation); clients never make session ids"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "assistant"
    type: "boolean"
    req: false
    desc: "A chat with the caller's Assistant: only the caller opens it, it is never shared"
    example: null
  - name: "kind"
    type: "string | null"
    req: false
    desc: "`chat` (default) or `run`; an agent's session is made by `agents.set`"
    example: null
  - name: "members"
    type: "array | null"
    req: false
    desc: "Users and teams of the organisation who may open it when `share` is `members`; a chat made for a team names the team here"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "The organisation (one the caller is a member of); when left out the project's, if the caller is in it, else the caller's working organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project the session belongs to"
    example: "office-report"
  - name: "share"
    type: "string | null"
    req: false
    desc: "Who may open it: `owner`, `members` or `org`; the organisation's `default_share` when left out"
    example: null
  - name: "title"
    type: "string | null"
    req: false
    desc: "Title"
    example: "Quarterly report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.create",
    "params": {
      "project_id": "office-report",
      "title": "Quarterly report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": "2026-12-04T10:15:00.000Z",
      "id": "s_20261204_101500_k3p9",
      "kind": "chat",
      "last_seq": 0,
      "org_id": "org_u_owner",
      "owner": "u_owner",
      "project_id": "office-report",
      "title": "Quarterly report",
      "updated": "2026-12-04T10:15:00.000Z"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`project_id`, the title, `share`, `members` or `kind` is not valid, an Assistant's chat is shared, or the caller is not a member of `org_id`"
  - code: -32004
    type: "project_not_found"
    when: "No project with this id: the caller may not open the one that has it"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.create

Makes a new session and returns its header. The Engine makes the id (`s_<yyyymmdd>_<hhmmss>_<4 random lowercase letters or digits>`, local time, so ids sort by start time); a client never chooses it. Use the returned `id` as `session_id` in chat requests, `sessions.put_messages` and `agents.set`.

The caller becomes the `owner`. Without `org_id` the session goes into the organisation of its project when the caller is in that one, else into the caller's working organisation (`users.switch`); with `org_id` the caller must be a member. Without `share`, the organisation's `default_share` is used. `kind` is `chat` (default) or `run`; an agent's own session is made by `agents.set`. With `project_id`, the session is routed to that project's storage rule.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.create` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a bad `project_id`, a title over 500 characters, or an unknown `share` or `kind`
2. Make the caller's user record when it is new
3. Pick the organisation: `org_id` when the caller is a member, else the project's when the caller is in it, else the caller's working organisation
4. Take `share`, else the organisation's `default_share`
5. Make the id and, with `project_id`, route the session to that project's storage rule
6. Save the header and return it

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a bad project_id, a title over 500 characters, or an …"]
    P0 --> P1["Make the caller's user record when it is new"]
    P1 --> P2["Pick the organisation: org_id when the caller is a member, else …"]
    P2 --> P3["Take share, else the organisation's default_share"]
    P3 --> P4["Make the id and, with project_id, route the session to that …"]
    P4 --> P5["Save the header and return it"]
    P5 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `assistant` | boolean | No | A chat with the caller's Assistant: only the caller opens it, it is never shared |
| `kind` | string \| null | No | `chat` (default) or `run`; an agent's session is made by `agents.set` |
| `members` | array \| null | No | Users and teams of the organisation who may open it when `share` is `members`; a chat made for a team names the team here |
| `org_id` | string \| null | No | The organisation (one the caller is a member of); when left out the project's, if the caller is in it, else the caller's working organisation |
| `project_id` | string \| null | No | The project the session belongs to |
| `share` | string \| null | No | Who may open it: `owner`, `members` or `org`; the organisation's `default_share` when left out |
| `title` | string \| null | No | Title |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.create",
  "params": {
    "project_id": "office-report",
    "title": "Quarterly report"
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
    "created": "2026-12-04T10:15:00.000Z",
    "id": "s_20261204_101500_k3p9",
    "kind": "chat",
    "last_seq": 0,
    "org_id": "org_u_owner",
    "owner": "u_owner",
    "project_id": "office-report",
    "title": "Quarterly report",
    "updated": "2026-12-04T10:15:00.000Z"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | `project_id`, the title, `share`, `members` or `kind` is not valid, an Assistant's chat is shared, or the caller is not a member of `org_id` | Fix the value named in the message; the same request fails again |
| `-32004` / `project_not_found` | No project with this id: the caller may not open the one that has it | Check the id (list the items first); it may have been removed |
| `-32010` / `session_store_unavailable` | The session's store could not be reached | Check that the store or model is reachable, then retry |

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
  "method": "sessions.create",
  "params": {
    "project_id": "office-report",
    "title": "Quarterly report"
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
  "method": "sessions.create",
  "params": {
    "project_id": "office-report",
    "title": "Quarterly report"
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

Each call makes a new session; it is not idempotent. The id says where the session was made and when: `s` a chat of Personal, `ps` in a project, `as` with the Assistant; in an organisation `os`, `ops`, `oas`, and `ots` for a team. It never changes, also when the session is moved or shared later; what it belongs to now is in its header, and no right comes from the id. Ids made before Engine 0.5.0 start with `s` everywhere.

- [`sessions.delete`](sessions.delete.md)
- [`sessions.events`](sessions.events.md)
- [`sessions.export`](sessions.export.md)
- [`sessions.get_blob`](sessions.get_blob.md)
- [`sessions.grants`](sessions.grants.md)
- [`sessions.header`](sessions.header.md)
- [`sessions.import`](sessions.import.md)
- [`sessions.index`](sessions.index.md)
- [`sessions.item`](sessions.item.md)
- [`sessions.list`](sessions.list.md)
- [`sessions.messages`](sessions.messages.md)
- [`sessions.page`](sessions.page.md)
- [`sessions.put_blob`](sessions.put_blob.md)
- [`sessions.put_messages`](sessions.put_messages.md)
- [`sessions.revoke_grants`](sessions.revoke_grants.md)
- [`sessions.search`](sessions.search.md)
- [`sessions.set_header`](sessions.set_header.md)

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
