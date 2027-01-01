---
method: "invites.create"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "invites"
summary: "Invites a person to an organisation with a role (admins); the code is in this reply only and works once. An invitation made by the Engine's owner also lets in a person who has no key yet"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "expires_in_days"
    type: "integer | null"
    req: false
    desc: "Days until the invitation ends, 1 to 365. Default: the setting `auth.invite_days` (7)"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "The person's name, at most 100 characters; they may change it when they accept"
    example: "Sita"
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "role"
    type: "string | null"
    req: false
    desc: "`admin`, `member` or `viewer` (default member)"
    example: "member"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "invites.create",
    "params": {
      "name": "Sita",
      "org_id": "org_acme",
      "role": "member"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "code": "inv-cluaiz-1f0c…9a1f",
      "created_at": "2027-01-01T10:00:00+00:00",
      "created_by": "u_owner",
      "expires_at": "2027-01-08T10:00:00+00:00",
      "hint": "inv-cluaiz-…9a1f",
      "id": "inv_5c0e7a91b2d4",
      "keys_left": 3,
      "name": "Sita",
      "new_user": true,
      "org_id": "org_acme",
      "role": "member"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32005
    type: "invite_limit"
    when: "The organisation has 100 open invitations: cancel one first"
  - code: -32005
    type: "org_deleting"
    when: "The organisation is marked for deletion"
  - code: -32602
    type: "invalid_params"
    when: "The role, name or number of days is not valid, or the organisation is a personal one"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# invites.create

Invites a person to an organisation (the owner and admins only). The reply has the code, `inv-cluaiz-…`, which is never shown again: give it to the person in a private way, as it is good for whoever holds it. It works once, until `expires_at`. An invitation made by the Engine's owner has `new_user` true: a person without a key may accept it and gets a user and an API key, and `keys_left` says how many more keys the setting `auth.max_api_keys` allows. An invitation of any other admin has `new_user` false: it is for people who already have a key.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `invites.create` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a code never goes through a model |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a `role` other than admin, member or viewer, a name over 100 characters or days outside 1 to 365
2. Check that the caller is an admin of the organisation
3. Refuse a personal organisation, one that is marked for deletion and one with 100 open invitations
4. Make a random code and save its SHA-256, the role and the end date
5. Return the invitation with its code

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a role other than admin, member or viewer, a name over …"]
    P0 --> P1["Check that the caller is an admin of the organisation"]
    P1 --> P2["Refuse a personal organisation, one that is marked for deleti …"]
    P2 --> P3["Make a random code and save its SHA-256, the role and the end …"]
    P3 --> P4["Return the invitation with its code"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `expires_in_days` | integer \| null | No | Days until the invitation ends, 1 to 365. Default: the setting `auth.invite_days` (7) |
| `name` | string \| null | No | The person's name, at most 100 characters; they may change it when they accept |
| `org_id` | string | Yes | The organisation |
| `role` | string \| null | No | `admin`, `member` or `viewer` (default member) |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids and codes with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "invites.create",
  "params": {
    "name": "Sita",
    "org_id": "org_acme",
    "role": "member"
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
    "code": "inv-cluaiz-1f0c…9a1f",
    "created_at": "2027-01-01T10:00:00+00:00",
    "created_by": "u_owner",
    "expires_at": "2027-01-08T10:00:00+00:00",
    "hint": "inv-cluaiz-…9a1f",
    "id": "inv_5c0e7a91b2d4",
    "keys_left": 3,
    "name": "Sita",
    "new_user": true,
    "org_id": "org_acme",
    "role": "member"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |
| `-32003` / `forbidden` | The caller is not an admin of the organisation | Call as an admin of the organisation |
| `-32005` / `invite_limit` | The organisation has 100 open invitations: cancel one first | Cancel an open invitation |
| `-32005` / `org_deleting` | The organisation is marked for deletion | Use another organisation |
| `-32602` / `invalid_params` | The role, name or number of days is not valid, or the organisation is a personal one | Fix the request against the Parameters table |
| `-32010` / `settings_not_saved` | permission.json could not be written | Check that the Cluaiz home can be written, then send the call again |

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
  "method": "invites.create",
  "params": {
    "name": "Sita",
    "org_id": "org_acme",
    "role": "member"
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
  "method": "invites.create",
  "params": {
    "name": "Sita",
    "org_id": "org_acme",
    "role": "member"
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

The Engine sends no message: the code reaches the person the way you choose. An invitation stops working when its maker is no longer an admin of the organisation. Invitations are good on this Engine only.

- [`invites.accept`](invites.accept.md)
- [`invites.cancel`](invites.cancel.md)
- [`invites.list`](invites.list.md)
- [`invites.show`](invites.show.md)
- [`orgs.add_member`](../orgs/orgs.add_member.md)

## Implementation reference

- [api/src/cep/methods/invites.rs](../../../../../api/src/cep/methods/invites.rs)
