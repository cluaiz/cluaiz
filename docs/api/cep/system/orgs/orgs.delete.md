---
method: "orgs.delete"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Marks an organisation for deletion after its `delete_after_days` setting (default 30) (admins); nothing is removed now, users and their other organisations stay"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.delete",
    "params": {
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "deleting_after": "2027-01-02T10:00:00.000Z",
      "id": "org_acme"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32602
    type: "invalid_params"
    when: "A personal organisation is not deleted"
---

# orgs.delete

Marks an organisation for deletion after its `delete_after_days` setting (default 30, set with `orgs.update`) (admins only). Nothing is removed by the call: its sessions stay readable for admins until `deleting_after`, and users and their other organisations are never touched. A personal organisation is not deleted. Until `deleting_after` an admin takes the deletion back with [`orgs.restore`](orgs.restore.md).

The server checks at start and then every hour. Once `deleting_after` has passed, each project of the organisation goes back to the Personal of the user who owns it, with its automations, their runs, its memory and its files; a chat in such a project goes to the Personal of the user who owns the chat, and is no longer shared with the organisation. Connections of a project go when its owner could not use them in the organisation. Then it removes every other session of the organisation (with its agents, blobs and saved KV, as `sessions.delete` does) and then the organisation's folder (`org.json`, `AGENTS.md`, memory, skills). A user whose active organisation it was goes back to their personal one. When a project cannot be moved or a session cannot be removed, the organisation is kept and the next check tries again.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.delete` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Refuse a personal organisation
3. Mark it for deletion after its `delete_after_days` setting (default 30)
4. Return it with `deleting_after`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Refuse a personal organisation"]
    P1 --> P2["Mark it for deletion after its delete_after_days setting (default 30)"]
    P2 --> P3["Return it with deleting_after"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `org_id` | string | Yes | The organisation |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.delete",
  "params": {
    "org_id": "org_acme"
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
    "deleting_after": "2027-01-02T10:00:00.000Z",
    "id": "org_acme"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id (list the items first); it may have been removed |
| `-32003` / `forbidden` | The caller is not an admin of the organisation | Call as a user with the needed role |
| `-32602` / `invalid_params` | A personal organisation is not deleted | Fix the value named in the message; the same request fails again |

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
  "method": "orgs.delete",
  "params": {
    "org_id": "org_acme"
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
  "method": "orgs.delete",
  "params": {
    "org_id": "org_acme"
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

Nothing is removed at once. About every hour the server removes organisations whose date has passed: their sessions (with agents, blobs and saved KV), then the organisation. Users and their other organisations stay.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
