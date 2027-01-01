---
method: "invites.show"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "invites"
summary: "What an invitation code is for, before it is accepted: the organisation, the role and the end date"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "code"
    type: "string | null"
    req: false
    desc: "The invitation code. Left out when the code is the Bearer token of the call"
    example: "inv-cluaiz-1f0c…9a1f"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "invites.show",
    "params": {
      "code": "inv-cluaiz-1f0c…9a1f"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "expires_at": "2027-01-08T10:00:00+00:00",
      "name": "Sita",
      "new_user": true,
      "org_id": "org_acme",
      "org_name": "Acme",
      "role": "member"
    }
  }
errors:
  - code: -32004
    type: "invite_not_found"
    when: "The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin"
  - code: -32602
    type: "invalid_params"
    when: "No `code` was sent"
---

# invites.show

What an invitation is for, before it is accepted: the organisation, the role, the person's name and the end date. A person without a key sends the code as the Bearer token and no parameters; a person with a key sends it as `code`. Looking at an invitation does not use it up.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `invites.show` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients: a code never goes through a model |
| Idempotent | Yes |
| Side effects | None |

Send the invitation code as the Bearer token when you have no key, else your own key and the code in `code`. A used, cancelled or ended code as the Bearer token is HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the open invitation of the Bearer token, or of `code`
2. Check that the organisation stands and that the maker of the invitation is still one of its admins
3. Return what the invitation gives

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the open invitation of the Bearer token, or of code"]
    P0 --> P1["Check that the organisation stands and that the maker of the …"]
    P1 --> P2["Return what the invitation gives"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `code` | string \| null | No | The invitation code. Left out when the code is the Bearer token of the call |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids and codes with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "invites.show",
  "params": {
    "code": "inv-cluaiz-1f0c…9a1f"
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
    "expires_at": "2027-01-08T10:00:00+00:00",
    "name": "Sita",
    "new_user": true,
    "org_id": "org_acme",
    "org_name": "Acme",
    "role": "member"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | The code or key is wrong, used, cancelled or has ended | Ask for a new invitation, or send your own key |
| `-32004` / `invite_not_found` | The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin | Ask for a new invitation |
| `-32602` / `invalid_params` | No `code` was sent | Fix the request against the Parameters table |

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
  "method": "invites.show",
  "params": {
    "code": "inv-cluaiz-1f0c…9a1f"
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
  "method": "invites.show",
  "params": {
    "code": "inv-cluaiz-1f0c…9a1f"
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

With `new_user` false, a person needs a key of their own to accept.

- [`invites.accept`](invites.accept.md)
- [`invites.cancel`](invites.cancel.md)
- [`invites.create`](invites.create.md)
- [`invites.list`](invites.list.md)
- [`orgs.add_member`](../orgs/orgs.add_member.md)

## Implementation reference

- [api/src/cep/methods/invites.rs](../../../../../api/src/cep/methods/invites.rs)
