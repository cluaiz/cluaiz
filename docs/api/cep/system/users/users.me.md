---
method: "users.me"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "The calling user and the organisations they belong to"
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
    "method": "users.me",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "orgs": [
        {
          "id": "org_u_owner",
          "name": "Owner (personal)",
          "personal": true,
          "role": "admin"
        }
      ],
      "user": {
        "id": "u_owner",
        "name": "Owner"
      }
    }
  }
errors: []
---

# users.me

Returns the calling user and the organisations they belong to, with their role in each. The owner token is the local user `u_owner`; the first call makes the user and its personal organisation `org_u_owner`. `user.picture` is the version of the caller's picture; read the picture with [`users.picture`](users.picture.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `users.me` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Make the caller's user record when it is new
2. Return the user, the working organisation and each organisation with the caller's role

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Make the caller's user record when it is new"]
    P0 --> P1["Return the user, the working organisation and each organisation …"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "users.me",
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
        "id": "org_u_owner",
        "name": "Owner (personal)",
        "personal": true,
        "role": "admin"
      }
    ],
    "user": {
      "id": "u_owner",
      "name": "Owner"
    }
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
  "method": "users.me",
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
  "method": "users.me",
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

The owner token is the local user `u_owner`; its first call makes the personal organisation `org_u_owner`.

- [`users.list`](users.list.md)
- [`users.switch`](users.switch.md)
- [`users.update`](users.update.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
