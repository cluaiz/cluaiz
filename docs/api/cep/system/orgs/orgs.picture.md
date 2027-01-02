---
method: "orgs.picture"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "The logo or the banner of an organisation the caller belongs to; `orgs.update` sets them"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "which"
    type: "\"picture\" | \"banner\""
    req: true
    desc: "`logo` or `banner`"
    example: "logo"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.picture",
    "params": {
      "org_id": "org_acme",
      "which": "logo"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "org_id": "org_acme",
      "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…",
      "version": "9f2b61c07de4a853",
      "which": "logo"
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
---

# orgs.picture

The logo or the banner of an organisation, for everybody in it. `orgs.get` and `orgs.list` say with `logo` and `banner` which version there is, and `users.me` says it of the logo, so a client reads a picture again only when its version is new. [`orgs.update`](orgs.update.md) sets and removes them.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.picture` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients: a picture as text is of no use to a model |
| Idempotent | Yes |
| Side effects | None |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is in the organisation
2. Read the picture from the store
3. Return it as a data URL with its version, or null for both when there is none

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is in the organisation"]
    P0 --> P1["Read the picture from the store"]
    P1 --> P2["Return it as a data URL with its version, or null for both wh …"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `org_id` | string | Yes | The organisation |
| `which` | "picture" \| "banner" | Yes | `logo` or `banner` |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.picture",
  "params": {
    "org_id": "org_acme",
    "which": "logo"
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
    "org_id": "org_acme",
    "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…",
    "version": "9f2b61c07de4a853",
    "which": "logo"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |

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
  "method": "orgs.picture",
  "params": {
    "org_id": "org_acme",
    "which": "logo"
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
  "method": "orgs.picture",
  "params": {
    "org_id": "org_acme",
    "which": "logo"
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

A picture is a PNG, JPEG or WebP image of at most `auth.max_picture_kb` (200) KB. It is kept as an image file in `memory/orgs/<id>/` (`logo.webp`, `banner.webp`, or `.png` and `.jpg`), and as the record `org_logo` or `org_banner` in a configured store.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create_team`](orgs.create_team.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.delete_team`](orgs.delete_team.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.leave`](orgs.leave.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.restore`](orgs.restore.md)
- [`orgs.update`](orgs.update.md)
- [`orgs.update_team`](orgs.update_team.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
