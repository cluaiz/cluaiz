---
method: "lock.add"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "lock"
summary: "Locks a chat or project of the caller, or an organisation for the caller alone, at once. Nobody opens, reads, renames or deletes a locked chat or project, by the API, an AI tool or an automation either"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "thing"
    type: "string"
    req: true
    desc: "`chat:<session id>`, `project:<id>` or `org:<id>`"
    example: "project:prj_9d41f0a7c3be2586"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "lock.add",
    "params": {
      "thing": "project:prj_9d41f0a7c3be2586"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "locked": true,
      "thing": "project:prj_9d41f0a7c3be2586"
    }
  }
errors:
  - code: -32005
    type: "no_pin"
    when: "The caller has no PIN yet: `lock.set_up`"
  - code: -32004
    type: "thing_not_found"
    when: "No such chat, project or organisation for the caller"
  - code: -32002
    type: "forbidden"
    when: "Only the owner of a chat or project locks it (`data.needs: \"owner\"`)"
  - code: -32602
    type: "invalid_params"
    when: "Personal is not locked as an organisation; the App has its own lock (`lock.settings`)"
---

# lock.add

Locks a chat, a project or an organisation. From then on every method refuses it for everybody, also for the caller, until the caller opens it with `lock.open`. Only its owner locks a chat or project. An organisation is locked by each member for themselves: the other members work on. While its owner has locked it, nobody else renames or deletes it.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `lock.add` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a person gives the PIN, no AI tool |
| Idempotent | Yes |
| Side effects | The thing is closed at once |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller has a PIN
2. Check that the thing exists and that the caller may lock it
3. Save the lock; the thing is closed, also when it was open

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller has a PIN"]
    P0 --> P1["Check that the thing exists and that the caller may lock it"]
    P1 --> P2["Save the lock; the thing is closed, also when it was open"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `thing` | string | Yes | `chat:<session id>`, `project:<id>` or `org:<id>` |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "lock.add",
  "params": {
    "thing": "project:prj_9d41f0a7c3be2586"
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
    "thing": "project:prj_9d41f0a7c3be2586",
    "locked": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a value has the wrong form or a field is unknown | Fix the request against the Parameters table |
| `-32005` / `no_pin` | The caller has no PIN yet | Make one with `lock.set_up` |
| `-32004` / `thing_not_found` | No such chat, project or organisation for the caller | Check the id |
| `-32002` / `forbidden` | Only the owner of a chat or project locks it | Ask its owner |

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
  "method": "lock.add",
  "params": {
    "thing": "project:prj_9d41f0a7c3be2586"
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
  "method": "lock.add",
  "params": {
    "thing": "project:prj_9d41f0a7c3be2586"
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

A locked project closes its chats, files and artifacts too; a locked organisation everything in it. Other methods answer with `-32002`, `data.type: "locked"`, `data.thing` (what has to be opened), `data.locked_by` and `data.yours`. Automations and AI tools do not get in either. The personal place is not locked as an organisation.

- [`lock.status`](lock.status.md)
- [`lock.set_up`](lock.set_up.md)
- [`lock.change`](lock.change.md)
- [`lock.settings`](lock.settings.md)
- [`lock.check`](lock.check.md)
- [`lock.delete`](lock.delete.md)
- [`lock.open`](lock.open.md)
- [`lock.close`](lock.close.md)
- [`lock.turn_off`](lock.turn_off.md)

## Implementation reference

- [api/src/cep/methods/lock.rs](../../../../../api/src/cep/methods/lock.rs)
- [agents/src/memory/lock.rs](../../../../../agents/src/memory/lock.rs)
