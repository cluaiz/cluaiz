---
method: "users.update"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "users"
summary: "Changes the caller's own name, picture and banner, which their devices and colleagues see"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "banner"
    type: "string | null"
    req: false
    desc: "The caller's banner, as `picture`"
    example: null
  - name: "banner_pattern"
    type: "string | null"
    req: false
    desc: "A word the App draws the banner from while it has no picture, at most 200 bytes; the Engine only keeps it. Empty removes it"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "The caller's shown name, 1 to 100 characters in one line; leave out to keep it"
    example: "Sita Devi"
  - name: "picture"
    type: "string | null"
    req: false
    desc: "The caller's picture: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it"
    example: "data:image/webp;base64,UklGRh4AAABXRUJQ…"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "users.update",
    "params": {
      "name": "Sita Devi",
      "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "user": {
        "created": "2027-01-01T10:00:00.000Z",
        "id": "u_3f9ac01d5e7b2468",
        "name": "Sita Devi",
        "picture": "9f2b61c07de4a853"
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Nothing was sent, the name is empty or too long, or a picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed"
  - code: -32006
    type: "too_large"
    when: "A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed"
---

# users.update

Changes the caller's own shown name, picture and banner, one or more of them. The Engine keeps them, so every device of the user and every colleague sees the same ones. Nobody changes them for another user: there is no parameter for it, and the Engine's owner changes only their own. The user id, the keys and the name of the personal organisation stay as they are.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `users.update` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: an image is no text for a model |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse an empty or too long name, and a call with no field
2. Check each picture: size, type by its first bytes, width and height
3. Save the pictures, then the user with the name and their versions
4. Return the caller's user record

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse an empty or too long name, and a call with no field"]
    P0 --> P1["Check each picture: size, type by its first bytes, width and …"]
    P1 --> P2["Save the pictures, then the user with the name and their vers …"]
    P2 --> P3["Return the caller's user record"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `banner` | string \| null | No | The caller's banner, as `picture` |
| `banner_pattern` | string \| null | No | A word the App draws the banner from while it has no picture, at most 200 bytes; the Engine only keeps it. Empty removes it |
| `name` | string \| null | No | The caller's shown name, 1 to 100 characters in one line; leave out to keep it |
| `picture` | string \| null | No | The caller's picture: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "users.update",
  "params": {
    "name": "Sita Devi",
    "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…"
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
    "user": {
      "created": "2027-01-01T10:00:00.000Z",
      "id": "u_3f9ac01d5e7b2468",
      "name": "Sita Devi",
      "picture": "9f2b61c07de4a853"
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | Nothing was sent, the name is empty or too long, or a picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed | Fix the request as the message says |
| `-32006` / `too_large` | A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed | Send a smaller picture, or the owner raises `auth.max_picture_kb` |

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
  "method": "users.update",
  "params": {
    "name": "Sita Devi",
    "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…"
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
  "method": "users.update",
  "params": {
    "name": "Sita Devi",
    "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…"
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

A picture is checked by its content: the bytes must be a PNG, JPEG or WebP image and the type in the data URL must be the same. SVG is refused because it can hold scripts. The size limit is the owner's setting `auth.max_picture_kb` (200, at most 2048). A refused call changes nothing. Picture and banner are image files in `memory/users/<id>/` (`picture.webp`, `banner.webp`, or `.png` and `.jpg`), and the records `user_picture` and `user_banner` in a configured store.

- [`users.me`](users.me.md)
- [`users.picture`](users.picture.md)
- [`orgs.get`](../orgs/orgs.get.md)

## Implementation reference

- [api/src/cep/methods/profile.rs](../../../../../api/src/cep/methods/profile.rs)
