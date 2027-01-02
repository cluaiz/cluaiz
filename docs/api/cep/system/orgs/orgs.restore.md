---
method: "orgs.restore"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Takes back `orgs.delete` before its date (admins): the organisation is used again as before. Invitations that were open at the deletion stay ended"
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
    "method": "orgs.restore",
    "params": {
      "org_id": "org_acme"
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
    when: "No such organisation (also one that is removed already), or the caller is not a member"
  - code: -32002
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
---

# orgs.restore

Takes back a deletion before its date (the owner and admins only). `orgs.delete` only marks an organisation, so until `deleting_after` nothing of it is gone; this call removes the mark, and people can work in it again.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.restore` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Remove `deleting_after` and save
3. Return the organisation

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Remove deleting_after and save"]
    P1 --> P2["Return the organisation"]
    P2 --> R["JSON-RPC result or error"]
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
  "method": "orgs.restore",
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
| `-32004` / `org_not_found` | No such organisation (also one that is removed already), or the caller is not a member | Check the id with `orgs.list` |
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
  "method": "orgs.restore",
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
  "method": "orgs.restore",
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

After the date the organisation is removed and the call answers `org_not_found`. Open invitations were ended by `orgs.delete` and stay ended. An organisation that is not marked is returned as it is.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create_team`](orgs.create_team.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.delete_team`](orgs.delete_team.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.leave`](orgs.leave.md)
- [`orgs.picture`](orgs.picture.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.update`](orgs.update.md)
- [`orgs.update_team`](orgs.update_team.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
