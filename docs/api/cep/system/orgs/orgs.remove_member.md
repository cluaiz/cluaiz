---
method: "orgs.remove_member"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Takes a user out of an organisation (admins); their sessions stay theirs"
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
  - name: "role"
    type: "string | null"
    req: false
    desc: "`admin`, `member` or `viewer` (default member); ignored by `orgs.remove_member`"
    example: null
  - name: "user_id"
    type: "string"
    req: true
    desc: "The user"
    example: "u_sita"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.remove_member",
    "params": {
      "org_id": "org_acme",
      "user_id": "u_sita"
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
          "role": "member",
          "user": "u_sita"
        }
      ],
      "name": "Acme",
      "owner": "u_owner",
      "owner_name": "Owner",
      "personal": false
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
---

# orgs.remove_member

Takes a user out of an organisation (admins only). Sessions they own stay theirs; sessions shared with the organisation are no longer open to them.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.remove_member` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Take the user out of the member list
3. Return the organisation

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Take the user out of the member list"]
    P1 --> P2["Return the organisation"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `org_id` | string | Yes | The organisation |
| `role` | string \| null | No | `admin`, `member` or `viewer` (default member); ignored by `orgs.remove_member` |
| `user_id` | string | Yes | The user |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.remove_member",
  "params": {
    "org_id": "org_acme",
    "user_id": "u_sita"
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
        "role": "member",
        "user": "u_sita"
      }
    ],
    "name": "Acme",
    "owner": "u_owner",
    "owner_name": "Owner",
    "personal": false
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
  "method": "orgs.remove_member",
  "params": {
    "org_id": "org_acme",
    "user_id": "u_sita"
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
  "method": "orgs.remove_member",
  "params": {
    "org_id": "org_acme",
    "user_id": "u_sita"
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

The user's sessions stay theirs. Removing a user who is not a member changes nothing.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
