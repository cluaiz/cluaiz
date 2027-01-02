---
method: "orgs.create_team"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Makes a team in an organisation (admins). Its projects are open to everybody in it, and so is a chat with the team's id in its `members`"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "lead"
    type: "string | null"
    req: false
    desc: "The user who leads it; is put into the team too"
    example: "u_sita"
  - name: "name"
    type: "string"
    req: true
    desc: "Shown name, 1 to 100 characters in one line; no other team of the organisation has it"
    example: "Design"
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "projects"
    type: "string[]"
    req: false
    desc: "The projects it works on, all of them of the organisation: each opens to every user of the team"
    example: ["prj_9d41f0a7c3be2586"]
  - name: "task"
    type: "string"
    req: false
    desc: "What the team is for, at most 2000 characters"
    example: "Our website and its pictures"
  - name: "users"
    type: "string[]"
    req: false
    desc: "The users in it, all of them users of the organisation"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.create_team",
    "params": {
      "lead": "u_sita",
      "name": "Design",
      "org_id": "org_acme",
      "projects": [
        "prj_9d41f0a7c3be2586"
      ],
      "task": "Our website and its pictures"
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
          "picture": null,
          "role": "member",
          "user": "u_sita"
        }
      ],
      "name": "Acme",
      "owner": "u_owner",
      "owner_name": "Owner",
      "owner_picture": null,
      "personal": false,
      "settings": {},
      "team_id": "team_5b0c1e7d92af4836",
      "teams": [
        {
          "created": "2027-01-02T10:00:00.000Z",
          "id": "team_5b0c1e7d92af4836",
          "lead": "u_sita",
          "name": "Design",
          "projects": [
            "prj_9d41f0a7c3be2586"
          ],
          "task": "Our website and its pictures",
          "users": [
            "u_sita"
          ]
        }
      ]
    }
  }
errors:
  - code: -32004
    type: "org_not_found"
    when: "No such organisation, or the caller is not a member"
  - code: -32002
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32005
    type: "team_exists"
    when: "The organisation has a team with this name; upper and lower case are the same"
  - code: -32602
    type: "invalid_params"
    when: "The name is empty or too long, a user or project is not of the organisation, or it is a personal one; nothing was changed"
---

# orgs.create_team

Makes a team in an organisation (its owner and admins only). A team has a name, a task, a lead, its users and the projects it works on; all but the name can come later. Its projects open to every user in it, with the role they have in the organisation: a viewer reads, the others also write. A chat opens to the team with the team's id in its `members` and `share: members` ([`sessions.create`](../../ai-inference/sessions/sessions.create.md), [`sessions.set_header`](../../ai-inference/sessions/sessions.set_header.md)). `team_id` in the reply is the id of the new team.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.create_team` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin of the organisation
2. Refuse a personal organisation, an empty name and one that another team has
3. Check that every user and every project is of the organisation
4. Save `team.json` in the team's own folder, under a new random id
5. Return the organisation and the id of the team

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin of the organisation"]
    P0 --> P1["Refuse a personal organisation, an empty name and one that an …"]
    P1 --> P2["Check that every user and every project is of the organisation"]
    P2 --> P3["Save team.json in the team's own folder, under a new random id"]
    P3 --> P4["Return the organisation and the id of the team"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `lead` | string \| null | No | The user who leads it; is put into the team too |
| `name` | string | Yes | Shown name, 1 to 100 characters in one line; no other team of the organisation has it |
| `org_id` | string | Yes | The organisation |
| `projects` | string[] | No | The projects it works on, all of them of the organisation: each opens to every user of the team |
| `task` | string | No | What the team is for, at most 2000 characters |
| `users` | string[] | No | The users in it, all of them users of the organisation |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.create_team",
  "params": {
    "lead": "u_sita",
    "name": "Design",
    "org_id": "org_acme",
    "projects": [
      "prj_9d41f0a7c3be2586"
    ],
    "task": "Our website and its pictures"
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
    "created": "2026-12-03T10:00:00.000Z",
    "id": "org_acme",
    "members": [
      {
        "name": "Sita",
        "picture": null,
        "role": "member",
        "user": "u_sita"
      }
    ],
    "name": "Acme",
    "owner": "u_owner",
    "owner_name": "Owner",
    "owner_picture": null,
    "personal": false,
    "settings": {},
    "team_id": "team_5b0c1e7d92af4836",
    "teams": [
      {
        "created": "2027-01-02T10:00:00.000Z",
        "id": "team_5b0c1e7d92af4836",
        "lead": "u_sita",
        "name": "Design",
        "projects": [
          "prj_9d41f0a7c3be2586"
        ],
        "task": "Our website and its pictures",
        "users": [
          "u_sita"
        ]
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32004` / `org_not_found` | No such organisation, or the caller is not a member | Check the id with `orgs.list` |
| `-32002` / `forbidden` | The caller is not an admin of the organisation | Call as an admin of the organisation |
| `-32005` / `team_exists` | The organisation has a team with this name; upper and lower case are the same | Choose another name |
| `-32602` / `invalid_params` | The name is empty or too long, a user or project is not of the organisation, or it is a personal one; nothing was changed | Fix the request against the Parameters table |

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
  "method": "orgs.create_team",
  "params": {
    "lead": "u_sita",
    "name": "Design",
    "org_id": "org_acme",
    "projects": [
      "prj_9d41f0a7c3be2586"
    ],
    "task": "Our website and its pictures"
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
  "method": "orgs.create_team",
  "params": {
    "lead": "u_sita",
    "name": "Design",
    "org_id": "org_acme",
    "projects": [
      "prj_9d41f0a7c3be2586"
    ],
    "task": "Our website and its pictures"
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

Every user of the organisation sees its teams in `orgs.list` and `orgs.get`. The team's folder is `organisations/<org id>/teams/<team id>/`; its `.agents/` holds the instructions, rules, skills, AI agents, automations and notes that only this team's chats get. An id is never given twice, so what was shared with a deleted team stays closed also when a new team takes its name.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.delete_team`](orgs.delete_team.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.leave`](orgs.leave.md)
- [`orgs.picture`](orgs.picture.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.restore`](orgs.restore.md)
- [`orgs.update`](orgs.update.md)
- [`orgs.update_team`](orgs.update_team.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
