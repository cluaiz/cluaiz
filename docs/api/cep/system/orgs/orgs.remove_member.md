---
method: "orgs.remove_member"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Takes a user out of an organisation (admins); their sessions stay theirs. With `end_keys` the Engine's owner also ends their API keys, everywhere"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "end_keys"
    type: "boolean"
    req: false
    desc: "Also ends every API key of the user, for the whole Engine: their other organisations and their Personal too. Only the Engine's owner may send true. Default false: the keys stay"
    example: true
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "role"
    type: "string | null"
    req: false
    desc: "No effect here"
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
      "end_keys": true,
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
      "ended_keys": {
        "everywhere": true,
        "names": [
          "sita"
        ],
        "note": "These keys are ended for the whole Engine: they open nothing any more, in the user's other organisations and their Personal too"
      },
      "id": "org_acme",
      "members": [
        {
          "name": "Ravi",
          "picture": null,
          "role": "member",
          "user": "u_ravi"
        }
      ],
      "name": "Acme",
      "owner": "u_owner",
      "owner_name": "Owner",
      "owner_picture": null,
      "personal": false
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32004
    type: "member_not_found"
    when: "With `end_keys`: the user is not a member of the organisation; nothing was changed"
  - code: -32002
    type: "forbidden"
    when: "The caller is not an admin of the organisation, or sent `end_keys` and is not the Engine's owner; nothing was changed"
  - code: -32602
    type: "invalid_params"
    when: "`end_keys` for the Engine's owner; nothing was changed"
  - code: -32010
    type: "settings_not_saved"
    when: "With `end_keys`: permission.json could not be written; the user is still a member, and the message says if their keys are ended"
---

# orgs.remove_member

Takes a user out of an organisation (admins only). Sessions they own stay theirs; sessions shared with the organisation are no longer open to them. Their API keys stay, as they may belong to other organisations.

With `end_keys: true` the same call also ends every API key of the user, as `tokens.revoke` does, and `ended_keys` in the reply names them. A key belongs to the person and not to an organisation, so it ends **everywhere on this Engine**: in the user's other organisations and their Personal too. Only the Engine's owner may send it; an admin of the organisation who is not the Engine's owner gets `forbidden` and nobody is taken out. The access of the Engine's owner is never ended.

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

1. With `end_keys`: check that the caller is the Engine's owner and the user is not
2. Check that the caller is an admin of the organisation
3. With `end_keys`: check that the user is a member, then remove their keys and save
4. Take the user out of the member list and save
5. Return the organisation and, with `end_keys`, the names of the ended keys

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["With end_keys: check that the caller is the Engine's owner an …"]
    P0 --> P1["Check that the caller is an admin of the organisation"]
    P1 --> P2["With end_keys: check that the user is a member, then remove t …"]
    P2 --> P3["Take the user out of the member list and save"]
    P3 --> P4["Return the organisation and, with end_keys, the names of the …"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `end_keys` | boolean | No | Also ends every API key of the user, for the whole Engine: their other organisations and their Personal too. Only the Engine's owner may send true. Default false: the keys stay |
| `org_id` | string | Yes | The organisation |
| `role` | string \| null | No | No effect here |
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
    "end_keys": true,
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
    "ended_keys": {
      "everywhere": true,
      "names": [
        "sita"
      ],
      "note": "These keys are ended for the whole Engine: they open nothing any more, in the user's other organisations and their Personal too"
    },
    "id": "org_acme",
    "members": [
      {
        "name": "Ravi",
        "picture": null,
        "role": "member",
        "user": "u_ravi"
      }
    ],
    "name": "Acme",
    "owner": "u_owner",
    "owner_name": "Owner",
    "owner_picture": null,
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
| `-32004` / `member_not_found` | With `end_keys`: the user is not a member of the organisation; nothing was changed | Read the members with `orgs.get`. The owner of an organisation is no member of it and cannot be taken out |
| `-32002` / `forbidden` | The caller is not an admin of the organisation, or sent `end_keys` and is not the Engine's owner; nothing was changed | Call as a user with the needed role |
| `-32602` / `invalid_params` | `end_keys` for the Engine's owner; nothing was changed | Fix the request as the message says |
| `-32010` / `settings_not_saved` | With `end_keys`: permission.json could not be written; the user is still a member, and the message says if their keys are ended | Check that the Cluaiz home can be written, then send the call again |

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
    "end_keys": true,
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
    "end_keys": true,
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

The user's sessions stay theirs. Removing a user who is not a member changes nothing; with `end_keys` it is `member_not_found`, so that a wrong id ends nobody's keys. Both changes are made or none: the keys end first, and they come back if the organisation cannot be saved. Ending keys does not end an OpenID Connect sign-in of the person, and an answer that is being written goes on to its end. The user's work stays theirs: a new key for the same `user` (`tokens.create`) opens it again.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.update`](orgs.update.md)
- [`tokens.revoke`](../tokens/tokens.revoke.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
