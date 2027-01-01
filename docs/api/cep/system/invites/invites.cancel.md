---
method: "invites.cancel"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "invites"
summary: "Ends an open invitation of an organisation (admins): its code stops working at once"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "invite_id"
    type: "string"
    req: true
    desc: "The invitation's `id` in `invites.list`"
    example: "inv_5c0e7a91b2d4"
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "invites.cancel",
    "params": {
      "invite_id": "inv_5c0e7a91b2d4",
      "org_id": "org_acme"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "cancelled": "inv_5c0e7a91b2d4"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32004
    type: "invite_not_found"
    when: "The organisation has no open invitation with this id"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# invites.cancel

Ends an open invitation (the owner and admins only). Its code stops working at once and counts as a wrong key from then on. A person who has accepted it already stays a member: take them out with `orgs.remove_member`.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `invites.cancel` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Find the invitation of this organisation by its `invite_id`
3. Remove it and save the settings
4. Return its id

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Find the invitation of this organisation by its invite_id"]
    P1 --> P2["Remove it and save the settings"]
    P2 --> P3["Return its id"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `invite_id` | string | Yes | The invitation's `id` in `invites.list` |
| `org_id` | string | Yes | The organisation |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids and codes with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "invites.cancel",
  "params": {
    "invite_id": "inv_5c0e7a91b2d4",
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
    "cancelled": "inv_5c0e7a91b2d4"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |
| `-32004` / `invite_not_found` | The organisation has no open invitation with this id | Ask for a new invitation |
| `-32003` / `forbidden` | The caller is not an admin of the organisation | Call as an admin of the organisation |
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
  "method": "invites.cancel",
  "params": {
    "invite_id": "inv_5c0e7a91b2d4",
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
  "method": "invites.cancel",
  "params": {
    "invite_id": "inv_5c0e7a91b2d4",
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

An invitation of another organisation is `invite_not_found`.

- [`invites.accept`](invites.accept.md)
- [`invites.create`](invites.create.md)
- [`invites.list`](invites.list.md)
- [`invites.show`](invites.show.md)
- [`orgs.add_member`](../orgs/orgs.add_member.md)

## Implementation reference

- [api/src/cep/methods/invites.rs](../../../../../api/src/cep/methods/invites.rs)
