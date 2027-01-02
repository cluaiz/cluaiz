---
method: "orgs.leave"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "The caller leaves an organisation and its teams. Their own chats and projects stay theirs; what others shared there is closed to them"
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
    "method": "orgs.leave",
    "params": {
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "left": "org_acme",
      "working_org": "org_u_sita"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32005
    type: "org_owner"
    when: "The owner does not leave their organisation; they delete it with `orgs.delete`"
---

# orgs.leave

The caller leaves an organisation. They go out of its teams too, and their working organisation is their personal one again. Chats and projects they own stay theirs; what other people shared with them there is closed. The owner does not leave: they delete the organisation with [`orgs.delete`](orgs.delete.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.leave` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is in the organisation and is not its owner
2. Take them out of the members and of every team and save
3. Make their personal organisation the working one, if they worked in this one
4. Return the organisation they left and the one they work in now

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is in the organisation and is not its o …"]
    P0 --> P1["Take them out of the members and of every team and save"]
    P1 --> P2["Make their personal organisation the working one, if they wor …"]
    P2 --> P3["Return the organisation they left and the one they work in now"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `org_id` | string | Yes | The organisation |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.leave",
  "params": {
    "org_id": "org_acme"
  }
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "left": "org_acme",
    "working_org": "org_u_sita"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |
| `-32005` / `org_owner` | The owner does not leave their organisation; they delete it with `orgs.delete` | Delete the organisation with `orgs.delete` |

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
  "method": "orgs.leave",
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
  "method": "orgs.leave",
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

No admin is asked. To come back, an admin adds the person again or sends an invitation. Their API keys stay as they are.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create_team`](orgs.create_team.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.delete_team`](orgs.delete_team.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.picture`](orgs.picture.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.restore`](orgs.restore.md)
- [`orgs.update`](orgs.update.md)
- [`orgs.update_team`](orgs.update_team.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
