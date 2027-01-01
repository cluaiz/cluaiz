---
method: "invites.accept"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "invites"
summary: "Accepts an invitation, once. A caller with a key joins the organisation as the user they are. A person without a key sends the code as the Bearer token: they get a user and an API key, which is in this reply"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "code"
    type: "string | null"
    req: false
    desc: "The invitation code. Left out when the code is the Bearer token of the call"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "The name of a new person, at most 100 characters. Default: the name in the invitation"
    example: "Sita"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "invites.accept",
    "params": {
      "name": "Sita"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "key_name": "sita",
      "org_id": "org_acme",
      "org_name": "Acme",
      "role": "member",
      "token": "sk-cluaiz-1f0c…",
      "user": "u_3f9ac01d5e7b2468"
    }
  }
errors:
  - code: -32004
    type: "invite_not_found"
    when: "The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin"
  - code: -32005
    type: "already_member"
    when: "The caller is in the organisation already; the invitation stays open"
  - code: -32005
    type: "sign_in_first"
    when: "Only a person who already has a key can accept this invitation; it stays open"
  - code: -32005
    type: "token_limit"
    when: "The Engine has no free API key (`auth.max_api_keys`); the invitation stays open"
  - code: -32602
    type: "invalid_params"
    when: "No `code` was sent, or a new person has no name"
  - code: -32010
    type: "settings_not_saved"
    when: "permission.json could not be written"
---

# invites.accept

Accepts an invitation, once. A person without a key sends the code as the Bearer token: the Engine makes a user and an API key for them, and `token` in the reply is that key. Save it, as with `auth.key_storage` set to `hash` it cannot be shown again. A person who has a key signs in with it and sends the invitation as `code`: they join as the user they are and get no new key. The same code sent twice at the same moment is accepted once.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `invites.accept` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a code never goes through a model |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send the invitation code as the Bearer token when you have no key, else your own key and the code in `code`. A used, cancelled or ended code as the Bearer token is HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the open invitation of the Bearer token, or of `code`
2. Check that the organisation stands and that the maker of the invitation is still one of its admins
3. For a person without a key: make a user and an API key, if `auth.max_api_keys` allows one more
4. Add the user to the organisation with the role of the invitation
5. Remove the invitation and save the settings
6. Return the organisation, the role, the user and, for a new person, the key

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the open invitation of the Bearer token, or of code"]
    P0 --> P1["Check that the organisation stands and that the maker of the …"]
    P1 --> P2["For a person without a key: make a user and an API key, if au …"]
    P2 --> P3["Add the user to the organisation with the role of the invitat …"]
    P3 --> P4["Remove the invitation and save the settings"]
    P4 --> P5["Return the organisation, the role, the user and, for a new pe …"]
    P5 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `code` | string \| null | No | The invitation code. Left out when the code is the Bearer token of the call |
| `name` | string \| null | No | The name of a new person, at most 100 characters. Default: the name in the invitation |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids and codes with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "invites.accept",
  "params": {
    "name": "Sita"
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
    "key_name": "sita",
    "org_id": "org_acme",
    "org_name": "Acme",
    "role": "member",
    "token": "sk-cluaiz-1f0c…",
    "user": "u_3f9ac01d5e7b2468"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | The code or key is wrong, used, cancelled or has ended | Ask for a new invitation, or send your own key |
| `-32004` / `invite_not_found` | The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin | Ask for a new invitation |
| `-32005` / `already_member` | The caller is in the organisation already; the invitation stays open | Nothing to do: `orgs.get` shows your role |
| `-32005` / `sign_in_first` | Only a person who already has a key can accept this invitation; it stays open | Send the call with your own key and the invitation as `code` |
| `-32005` / `token_limit` | The Engine has no free API key (`auth.max_api_keys`); the invitation stays open | The owner raises `auth.max_api_keys` or revokes a key |
| `-32602` / `invalid_params` | No `code` was sent, or a new person has no name | Fix the request against the Parameters table |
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
  "method": "invites.accept",
  "params": {
    "name": "Sita"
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
  "method": "invites.accept",
  "params": {
    "name": "Sita"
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

A refused call leaves the invitation open. The new key has no end date and no limits of its own; the owner changes it with `tokens.rotate` or ends it with `tokens.revoke`. `orgs.remove_member` takes the person out of the organisation and leaves their key.

- [`invites.cancel`](invites.cancel.md)
- [`invites.create`](invites.create.md)
- [`invites.list`](invites.list.md)
- [`invites.show`](invites.show.md)
- [`orgs.add_member`](../orgs/orgs.add_member.md)

## Implementation reference

- [api/src/cep/methods/invites.rs](../../../../../api/src/cep/methods/invites.rs)
