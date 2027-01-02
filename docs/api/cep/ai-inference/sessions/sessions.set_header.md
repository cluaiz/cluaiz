---
method: "sessions.set_header"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Creates or changes a session's header (title, project, the app's own fields)"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields for this session (pinned, tags, model, …), replaced whole; null clears"
    example: null
  - name: "members"
    type: "array | null"
    req: false
    desc: "Users who may open it when `share` is `members`, and teams of its organisation (`orgs.create_team`)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "The organisation the session belongs to (one the caller is a member of); a new session gets the caller's personal organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project the session belongs to; null: no project; leave out to keep it"
    example: "office-report"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
  - name: "share"
    type: "string | null"
    req: false
    desc: "Who may open it: `owner`, `members` (the users in `members`) or `org` (every member of its organisation). Only its owner or an admin of its organisation changes this"
    example: null
  - name: "title"
    type: "string | null"
    req: false
    desc: "New title; null clears it; leave out to keep it"
    example: "Quarterly report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.set_header",
    "params": {
      "project_id": "office-report",
      "session_id": "c1",
      "title": "Quarterly report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "c1",
      "last_seq": 12,
      "project_id": "office-report",
      "title": "Quarterly report"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`project_id` or the title is empty or too long"
  - code: -32004
    type: "project_not_found"
    when: "No project with this id: the caller may not open the one that has it"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.set_header

Creates or changes a session's header. A field left out stays as it is; `null` clears it. Naming a project also records the session's route, so the project's storage rule and the project's folder (for chat requests without `project_id`) apply to the session from then on.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.set_header` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the session
2. Refuse a bad `project_id` or a title over 500 characters
3. With `project_id`, route the session to that project's storage rule from now on
4. A session without an owner becomes the caller's, in the caller's working organisation
5. Changing `org_id`, `share` or `members` needs the session's owner or an organisation admin
6. Save the change and return the header

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the session"]
    P0 --> P1["Refuse a bad project_id or a title over 500 characters"]
    P1 --> P2["With project_id, route the session to that project's storage rule …"]
    P2 --> P3["A session without an owner becomes the caller's, in the caller's …"]
    P3 --> P4["Changing org_id, share or members needs the session's owner or an …"]
    P4 --> P5["Save the change and return the header"]
    P5 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `app` | any | No | The app's own fields for this session (pinned, tags, model, …), replaced whole; null clears |
| `members` | array \| null | No | Users who may open it when `share` is `members`, and teams of its organisation (`orgs.create_team`) |
| `org_id` | string \| null | No | The organisation the session belongs to (one the caller is a member of); a new session gets the caller's personal organisation |
| `project_id` | string \| null | No | The project the session belongs to; null: no project; leave out to keep it |
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions |
| `share` | string \| null | No | Who may open it: `owner`, `members` (the users in `members`) or `org` (every member of its organisation). Only its owner or an admin of its organisation changes this |
| `title` | string \| null | No | New title; null clears it; leave out to keep it |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.set_header",
  "params": {
    "project_id": "office-report",
    "session_id": "c1",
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
    "id": "c1",
    "last_seq": 12,
    "project_id": "office-report",
    "title": "Quarterly report"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | `project_id` or the title is empty or too long | Fix the value named in the message; the same request fails again |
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
  "method": "sessions.set_header",
  "params": {
    "project_id": "office-report",
    "session_id": "c1",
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
  "method": "sessions.set_header",
  "params": {
    "project_id": "office-report",
    "session_id": "c1",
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

Fields left out keep their value; `null` clears a field.

The id of a team in `members` stands for everybody who is in the team now. In an organisation a user in `members` opens the session only while they are in the organisation, with the role they have there now: a viewer reads and does not write. A session in its owner's personal organisation is open to every user it lists, who read and write.

- [`sessions.create`](sessions.create.md)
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

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
