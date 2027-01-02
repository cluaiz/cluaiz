---
method: "orgs.list"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Organisations the caller belongs to, with the names of their people. One the caller has locked has `locked` and no people, teams or text (`lock.open`)"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "orgs": [
        {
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
      ]
    }
  }
errors: []
---

# orgs.list

Lists the organisations the caller owns or is a member of. `personal` marks the caller's own organisation, made with the user. Each member has the `name` shown on this Engine, and `owner_name` is that of the organisation's owner, as in `orgs.get`; so are `picture` and `owner_picture`.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Make the caller's user record when it is new
2. Find every organisation the caller belongs to
3. Return them with the names of their people

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Make the caller's user record when it is new"]
    P0 --> P1["Find every organisation the caller belongs to"]
    P1 --> P2["Return them with the names of their people"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.list",
  "params": {}
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "orgs": [
      {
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
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |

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
  "method": "orgs.list",
  "params": {}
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
  "method": "orgs.list",
  "params": {}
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

Read only. Includes the caller's personal organisation.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
