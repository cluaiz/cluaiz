---
method: "orgs.update"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Changes an organisation's name, text, logo, banner, rules or settings (admins); what is not sent stays"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "about"
    type: "string | null"
    req: false
    desc: "What the organisation does, in its own words, at most 2000 characters; empty removes it"
    example: null
  - name: "banner"
    type: "string | null"
    req: false
    desc: "The banner, as `logo`"
    example: null
  - name: "banner_pattern"
    type: "string | null"
    req: false
    desc: "A word the App draws the banner from while it has no picture; the Engine only keeps it. Empty removes it"
    example: null
  - name: "logo"
    type: "string | null"
    req: false
    desc: "The logo: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "New name"
    example: null
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "rules"
    type: "string | null"
    req: false
    desc: "The organisation's rules (`AGENTS.md`), replaced whole; sent before every session's own rules"
    example: "Answer in English."
  - name: "settings"
    type: "any"
    req: false
    desc: "The organisation's own choices, replaced whole: `delete_after_days` (default 30), `default_share` for new sessions (`owner`, `members` or `org`), `voice` for its calls: `think_mode` (`off`, `on` or `auto`) and `reasoning_effort` as for chats, else as in `config.get`"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.update",
    "params": {
      "org_id": "org_acme",
      "rules": "Answer in English."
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
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32003
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32602
    type: "invalid_params"
    when: "A text is too long, or a picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed"
  - code: -32006
    type: "too_large"
    when: "A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed"
---

# orgs.update

Changes an organisation's name or its rules (admins only). Rules are replaced
whole in the configured primary and replicas through the existing outbox, with
a native copy at `memory/orgs/<id>/AGENTS.md`. An empty string clears the rules.
A save error can follow an earlier successful store write; it does not roll
that write back. Organisation removal deletes the saved rule record too.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.update` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse rules over 256 KiB, an `about` over 2000 characters, and a picture that is too large or no PNG, JPEG or WebP image
2. Check that the caller is an admin of the organisation
3. Change the name, the text, the pictures, the settings (`default_share` is owner, members or org) and the rules that were sent
4. Return the organisation

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a text that is too long and a picture that is none"]
    P0 --> P1["Check that the caller is an admin of the organisation"]
    P1 --> P2["Change the name, text, pictures, settings and rules that were sent"]
    P2 --> P3["Return the organisation"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `about` | string \| null | No | What the organisation does, in its own words, at most 2000 characters; empty removes it |
| `banner` | string \| null | No | The banner, as `logo` |
| `banner_pattern` | string \| null | No | A word the App draws the banner from while it has no picture; the Engine only keeps it. Empty removes it |
| `logo` | string \| null | No | The logo: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it |
| `name` | string \| null | No | New name |
| `org_id` | string | Yes | The organisation |
| `rules` | string \| null | No | The organisation's rules (`AGENTS.md`), replaced whole; sent before every session's own rules |
| `settings` | any | No | The organisation's own choices, replaced whole: `delete_after_days` (default 30), `default_share` for new sessions (`owner`, `members` or `org`), `voice` for its calls: `think_mode` (`off`, `on` or `auto`) and `reasoning_effort` as for chats, else as in `config.get` |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

### Thinking in voice calls

`settings.voice` holds how much the chat model thinks before a spoken answer in the calls of this organisation. It uses the
names and values of the chat settings. Written chats and background jobs keep their own settings.

```json
{ "org_id": "org_acme", "settings": { "voice": { "think_mode": "on", "reasoning_effort": "low" } } }
```

| `think_mode` | In a call |
|---|---|
| `off` | The model answers at once. A model that always thinks gets a budget of zero, so it closes its thinking and answers |
| `on` | It may think up to `reasoning_effort`; the caller hears the answer after that |
| `auto` | As in chats: the model may think, and models without thinking just answer |

A key left out takes the Engine's value: `voice.think_mode` and `voice.reasoning_effort` of `config.set`. The next answer uses a change.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.update",
  "params": {
    "org_id": "org_acme",
    "rules": "Answer in English."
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
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id (list the items first); it may have been removed |
| `-32003` / `forbidden` | The caller is not an admin of the organisation | Call as a user with the needed role |
| `-32006` / `too_large` | A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed | Send a smaller picture |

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
  "method": "orgs.update",
  "params": {
    "org_id": "org_acme",
    "rules": "Answer in English."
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
  "method": "orgs.update",
  "params": {
    "org_id": "org_acme",
    "rules": "Answer in English."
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

`logo` and `banner` in a reply are versions: read the picture with [`orgs.picture`](orgs.picture.md). Everybody in the organisation sees the name, the text and the pictures. Fields left out keep their value; `settings` is one field, so send all of its keys. The rules are read when an agent runs (`agents.run`) in the organisation's sessions.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create`](orgs.create.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.list`](orgs.list.md)
- [`orgs.remove_member`](orgs.remove_member.md)

## Implementation reference

- [api/src/cep/methods/orgs.rs](../../../../../api/src/cep/methods/orgs.rs)
