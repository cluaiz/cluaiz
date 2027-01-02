---
method: "orgs.get"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "One organisation the caller belongs to, with the names of its people and its rules (AGENTS.md)"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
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
    "method": "orgs.get",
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
          "picture": "9f2b61c07de4a853",
          "role": "member",
          "user": "u_sita"
        }
      ],
      "name": "Acme",
      "owner": "u_owner",
      "owner_name": "Owner",
      "owner_picture": null,
      "personal": false,
      "rules": "Answer in English."
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
---

# orgs.get

Returns one organisation the caller belongs to, with its members and its rules (`AGENTS.md`). Each member has the `name` shown on this Engine, and `owner_name` is that of the organisation's owner; a user whose record is gone or cannot be read has null. `picture` and `owner_picture` are the version of the person's picture, which changes with every new one: read the picture itself with [`users.picture`](../users/users.picture.md) when the version is new to you. It is null for a person without a picture, and for a member who was only added and has not come in yet. `about` is the organisation's own text and `teams` its teams, each with the ids of its people; `logo` and `banner` are versions of its pictures ([`orgs.picture`](orgs.picture.md)). A field is left out when there is nothing in it. An organisation the caller is not in answers `org_not_found`, so its existence is not told.

Rules come from the configured primary. Files primary reads the native
`AGENTS.md`; database primary reads its organisation-scoped rule record. An
absent rule is empty. A failed primary read returns an error.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.get` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is a member
2. Read the organisation, the names of its people and its rules (AGENTS.md)
3. Return them

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is a member"]
    P0 --> P1["Read the organisation, the names of its people and its rules …"]
    P1 --> P2["Return them"]
    P2 --> R["JSON-RPC result or error"]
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
  "method": "orgs.get",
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
    "created": "2026-12-03T10:00:00.000Z",
    "id": "org_acme",
    "members": [
      {
        "name": "Sita",
        "picture": "9f2b61c07de4a853",
        "role": "member",
        "user": "u_sita"
      }
    ],
    "name": "Acme",
    "owner": "u_owner",
    "owner_name": "Owner",
    "owner_picture": null,
    "personal": false,
    "rules": "Answer in English."
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id (list the items first); it may have been removed |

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
  "method": "orgs.get",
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
  "method": "orgs.get",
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

Read only. A non-member gets `org_not_found`, the same as for a missing organisation: names are shown to the people of the organisation only. They are read from the users at each call and not saved in the organisation.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
