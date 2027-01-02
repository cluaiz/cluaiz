---
method: "orgs.create"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Makes an organisation; the caller is its owner and admin"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "name"
    type: "string"
    req: true
    desc: "Shown name"
    example: "Acme"
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Id (`org_` and letters, digits, `_`, `-`). Leave it out: then it is random and says nothing of the name"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.create",
    "params": {
      "name": "Acme"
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
      "personal": false
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The name is empty, or the id is not valid or a personal one (`org_u_`…)"
  - code: -32009
    type: "org_exists"
    when: "An organisation with this id exists"
---

# orgs.create

Makes an organisation. The caller is its owner and admin. Without `org_id` it gets a random id, which says nothing of the name, so a new name changes nothing else. The Engine makes its work folder `<CLUAIZ_HOME>/organisations/<id>/` with an empty `CLUAIZ.md` and `.agents/`. Sessions join it with `sessions.set_header` (`org_id`).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.create` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a name outside 1 to 200 characters
2. Take `org_id`, or make a random one
3. Refuse an id that exists (`org_exists`)
4. Save the organisation with the caller as owner
5. Make its work folder
6. Return it

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a name outside 1 to 200 characters"]
    P0 --> P1["Take org_id, or make a random one"]
    P1 --> P2["Refuse an id that exists (org_exists)"]
    P2 --> P3["Save the organisation with the caller as owner"]
    P3 --> P4["Make its work folder"]
    P4 --> P5["Return it"]
    P5 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | Shown name |
| `org_id` | string \| null | No | Id (`org_` and letters, digits, `_`, `-`). Leave it out: then it is random and says nothing of the name |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.create",
  "params": {
    "name": "Acme"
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
    "personal": false
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | The name is empty, or the id is not valid or a personal one (`org_u_`…) | Fix the value named in the message; the same request fails again |
| `-32009` / `org_exists` | An organisation with this id exists | Use another id, or read the existing item |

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
  "method": "orgs.create",
  "params": {
    "name": "Acme"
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
  "method": "orgs.create",
  "params": {
    "name": "Acme"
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

The caller is the owner and an admin.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
