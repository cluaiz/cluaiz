---
method: "orgs.delete_team"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Deletes a team (admins). Its people stay in the organisation; what was shared with the team is closed to them, unless it is open to them in another way"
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
  - name: "team_id"
    type: "string"
    req: true
    desc: "The team"
    example: "team_5b0c1e7d92af4836"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.delete_team",
    "params": {
      "org_id": "org_acme",
      "team_id": "team_5b0c1e7d92af4836"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": "2026-12-03T10:00:00.000Z",
      "id": "org_acme",
      "members": [
        {
          "name": "Sita",
          "picture": null,
          "role": "member",
          "user": "u_sita"
        }
      ],
      "name": "Acme",
      "owner": "u_owner",
      "owner_name": "Owner",
      "owner_picture": null,
      "personal": false,
      "settings": {}
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32004
    type: "team_not_found"
    when: "The organisation has no such team"
  - code: -32002
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
---

# orgs.delete_team

Deletes a team (the owner and admins only). Its people stay in the organisation. Chats and projects that were shared with the team stay where they are, and are closed to the people who could open them only through the team.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.delete_team` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Find the team
3. Remove it and save
4. Return the organisation

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Find the team"]
    P1 --> P2["Remove it and save"]
    P2 --> P3["Return the organisation"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `org_id` | string | Yes | The organisation |
| `team_id` | string | Yes | The team |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.delete_team",
  "params": {
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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
    "created": "2026-12-03T10:00:00.000Z",
    "id": "org_acme",
    "members": [
      {
        "name": "Sita",
        "picture": null,
        "role": "member",
        "user": "u_sita"
      }
    ],
    "name": "Acme",
    "owner": "u_owner",
    "owner_name": "Owner",
    "owner_picture": null,
    "personal": false,
    "settings": {}
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |
| `-32004` / `team_not_found` | The organisation has no such team | Read the teams with `orgs.get` |
| `-32002` / `forbidden` | The caller is not an admin of the organisation | Call as an admin of the organisation |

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
  "method": "orgs.delete_team",
  "params": {
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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
  "method": "orgs.delete_team",
  "params": {
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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

The id stays in the `members` of what was shared and opens nothing. `projects.update` refuses a list with the id of a team that is gone: leave it out.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create_team`](orgs.create_team.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.leave`](orgs.leave.md)
- [`orgs.picture`](orgs.picture.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.restore`](orgs.restore.md)
- [`orgs.update`](orgs.update.md)
- [`orgs.update_team`](orgs.update_team.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
