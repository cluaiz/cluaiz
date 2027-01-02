---
method: "users.picture"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "The picture or banner of the caller, or of a user in one of the caller's organisations; with a banner comes `pattern`, the word it is drawn from while there is no picture"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "user_id"
    type: "string | null"
    req: false
    desc: "The user; default: the caller"
    example: "u_3f9ac01d5e7b2468"
  - name: "which"
    type: "\"picture\" | \"banner\""
    req: false
    desc: "`picture` (default) or `banner`"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "users.picture",
    "params": {
      "user_id": "u_3f9ac01d5e7b2468"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…",
      "user_id": "u_3f9ac01d5e7b2468",
      "version": "9f2b61c07de4a853"
    }
  }
errors:
  - code: -32004
    type: "user_not_found"
    when: "No such user, or one whose picture the caller may not see"
---

# users.picture

The picture or the banner of the caller, or of a colleague: a user in an organisation the caller belongs to too. An organisation shows the picture of its owner, and of a user who came in by an act of their own (`invites.accept`, `users.switch` to it) or was added by the Engine's owner. Anybody can make an organisation and add anybody to it, so being added alone shows nothing. For anybody else the answer is `user_not_found`, the same as for a user that does not exist. A user without one has `version` and `picture` null; with `which: banner` there is also `pattern`, the word the banner is drawn from when there is no picture.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `users.picture` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients: an image is no text for a model |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Take `user_id`, or the caller
2. Check that it is the caller, or a colleague who is shown in a common organisation
3. Return the picture or banner as a data URL with its version

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Take user_id, or the caller"]
    P0 --> P1["Check that it is the caller, or a colleague who is shown in a …"]
    P1 --> P2["Return the picture or banner as a data URL with its version"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `user_id` | string \| null | No | The user; default: the caller |
| `which` | "picture" \| "banner" | No | `picture` (default) or `banner` |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "users.picture",
  "params": {
    "user_id": "u_3f9ac01d5e7b2468"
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
    "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…",
    "user_id": "u_3f9ac01d5e7b2468",
    "version": "9f2b61c07de4a853"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `user_not_found` | No such user, or one whose picture the caller may not see | Read the people of an organisation with `orgs.get`; only a person with a `picture` there has one you can see |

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
  "method": "users.picture",
  "params": {
    "user_id": "u_3f9ac01d5e7b2468"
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
  "method": "users.picture",
  "params": {
    "user_id": "u_3f9ac01d5e7b2468"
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

Read only. `version` is the value of `picture` or `banner` in `users.me` and `orgs.get`: keep the picture with it and ask again only when it changes.

- [`users.me`](users.me.md)
- [`users.update`](users.update.md)
- [`orgs.get`](../orgs/orgs.get.md)

## Implementation reference

- [api/src/cep/methods/profile.rs](../../../../../api/src/cep/methods/profile.rs)
