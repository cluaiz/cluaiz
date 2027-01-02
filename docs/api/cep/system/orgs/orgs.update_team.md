---
method: "orgs.update_team"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "orgs"
summary: "Changes a team's name, task, lead, users or projects (admins; the owner of a project gives it to a team or takes it back themselves). Who comes in opens at once what the team has, who goes out loses it"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "add"
    type: "string[]"
    req: false
    desc: "Users to put into the team; who is in it already stays"
    example: ["u_sita"]
  - name: "add_projects"
    type: "string[]"
    req: false
    desc: "Projects to give to the team; one it has already stays"
    example: null
  - name: "lead"
    type: "string | null"
    req: false
    desc: "The user who leads it, who is put into the team too; null: nobody; leave out to keep it"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "New name; leave out to keep it"
    example: null
  - name: "org_id"
    type: "string"
    req: true
    desc: "The organisation"
    example: "org_acme"
  - name: "remove"
    type: "string[]"
    req: false
    desc: "Users to take out of the team; who is not in it is passed over. A lead who goes leads it no more"
    example: null
  - name: "remove_projects"
    type: "string[]"
    req: false
    desc: "Projects to take from the team; one it does not have is passed over"
    example: null
  - name: "task"
    type: "string | null"
    req: false
    desc: "What the team is for, at most 2000 characters; empty removes it"
    example: null
  - name: "team_id"
    type: "string"
    req: true
    desc: "The team"
    example: "team_5b0c1e7d92af4836"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "orgs.update_team",
    "params": {
      "add": [
        "u_sita"
      ],
      "org_id": "org_acme",
      "team_id": "team_5b0c1e7d92af4836"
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
  - code: -32004
    type: "team_not_found"
    when: "The organisation has no such team"
  - code: -32002
    type: "forbidden"
    when: "The caller is not an admin of the organisation"
  - code: -32005
    type: "team_exists"
    when: "Another team of the organisation has this name"
  - code: -32602
    type: "invalid_params"
    when: "The name is empty or too long, or a user or project is not of the organisation; nothing was changed"
---

# orgs.update_team

Changes the name, task, lead, users or projects of a team. The owner and admins of the organisation change all of it; a user who owns a project gives that project to a team or takes it back themselves. Who comes in opens at once everything the team has; who goes out loses it at once, unless it is open to them in another way. What is taken out is done before what is put in.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `orgs.update_team` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller is an admin, or changes only projects of their own
2. Find the team
3. Refuse a name that another team has, and users or projects that are not of the organisation
4. Change the team and save its `team.json`
5. Return the organisation and the id of the team

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller is an admin, or changes only projects o …"]
    P0 --> P1["Find the team"]
    P1 --> P2["Refuse a name that another team has, and users or projects th …"]
    P2 --> P3["Change the team and save its team.json"]
    P3 --> P4["Return the organisation and the id of the team"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `add` | string[] | No | Users to put into the team; who is in it already stays |
| `add_projects` | string[] | No | Projects to give to the team; one it has already stays |
| `lead` | string \| null | No | The user who leads it, who is put into the team too; null: nobody; leave out to keep it |
| `name` | string \| null | No | New name; leave out to keep it |
| `org_id` | string | Yes | The organisation |
| `remove` | string[] | No | Users to take out of the team; who is not in it is passed over. A lead who goes leads it no more |
| `remove_projects` | string[] | No | Projects to take from the team; one it does not have is passed over |
| `task` | string \| null | No | What the team is for, at most 2000 characters; empty removes it |
| `team_id` | string | Yes | The team |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "orgs.update_team",
  "params": {
    "add": [
      "u_sita"
    ],
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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
| `-32004` / `team_not_found` | The organisation has no such team | Read the teams with `orgs.get` |
| `-32002` / `forbidden` | The caller is not an admin of the organisation | Call as an admin of the organisation, or send only projects you own |
| `-32005` / `team_exists` | Another team of the organisation has this name | Choose another name |
| `-32602` / `invalid_params` | The name is empty or too long, or a user or project is not of the organisation; nothing was changed | Fix the request against the Parameters table |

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
  "method": "orgs.update_team",
  "params": {
    "add": [
      "u_sita"
    ],
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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
  "method": "orgs.update_team",
  "params": {
    "add": [
      "u_sita"
    ],
    "org_id": "org_acme",
    "team_id": "team_5b0c1e7d92af4836"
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

Two calls at the same time both stay. A person who leaves the organisation or is taken out of it goes out of all its teams, and does not come back into them when they join again.

- [`orgs.add_member`](orgs.add_member.md)
- [`orgs.create_team`](orgs.create_team.md)
- [`orgs.delete`](orgs.delete.md)
- [`orgs.delete_team`](orgs.delete_team.md)
- [`orgs.get`](orgs.get.md)
- [`orgs.leave`](orgs.leave.md)
- [`orgs.picture`](orgs.picture.md)
- [`orgs.remove_member`](orgs.remove_member.md)
- [`orgs.restore`](orgs.restore.md)
- [`orgs.update`](orgs.update.md)

## Implementation reference

- [api/src/cep/methods/org_teams.rs](../../../../../api/src/cep/methods/org_teams.rs)
- [agents/src/memory/directory_org.rs](../../../../../agents/src/memory/directory_org.rs)
