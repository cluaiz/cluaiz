---
method: "prompts.list"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "prompts"
summary: "Every prompt the Engine sends to a model: id, description, variables, the text in use, and whether it is the user's text"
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
    "method": "prompts.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "prompts": [
        {
          "description": "Tells a chat model with tools which folder they run in.",
          "id": "tools.workspace",
          "overridden": false,
          "text": "Tools run in the project folder {{folder}}. Use paths relative to it (\".\" is the project folder).",
          "variables": [
            "folder"
          ]
        }
      ]
    }
  }
errors:
  - code: -32010
    type: "prompt_not_read"
    when: "The configured prompt primary could not be read"
---

# prompts.list

List every instruction the Engine itself sends to a model, with the text in use now. Use it to show the prompts in a settings screen, or to check whether a user's text replaced a default.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `prompts.list` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `read` |
| Side effects | Read only |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Read the default prompts embedded in the Engine
2. For each, read the configured primary override; use the default when none exists
3. Return them in the order of the defaults

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Read the default prompts embedded in the Engine"]
    P0 --> P1["For each, read the configured primary override; use the default when none exists"]
    P1 --> P2["Return them in the order of the defaults"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

None. Send `params: {}`; unknown parameters are rejected.

## Request examples

### 1. Basic request

Lists every prompt.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "prompts.list",
  "params": {}
}
```

## The prompts

| Id | What it is | Variables |
|---|---|---|
| `agent.system` | The terminal agent's own instructions, at the start of its system prompt (AGENTS.md files and skills follow it) | `folder`, `os`, `arch`, `shell` |
| `agent.init` | What `/init` asks the agent to do: write the project's `.agents/AGENTS.md`, for code or for documents | `path` |
| `agent.compact` | What `/compact` asks the model for (the conversation follows it) | none |
| `agent.compact_system` | The system prompt of the `/compact` request | none |
| `agent.compact_summary` | After `/compact`, the message that carries the summary | `summary` |
| `agent.compact_ack` | After `/compact`, the assistant reply to the summary | none |
| `agent.call_unreadable` | Told to the model when a tool call of its answer could not be read; nothing ran, and it answers again (at most twice in a row) | `call` |
| `chat.thinking_close` | Written into the model's thinking when the thinking budget runs out or the user skips it, before the end-of-thinking tag, so the model answers from what it has thought (Qwen's early-stopping prompt). `reasoning_budget_message` replaces it | none |
| `agent.no_answer` | Told to the model when its answer had no text and no call outside its thinking; it answers again (at most twice in a row) | none |
| `agent.call_repeated` | The result of a tool call that repeats an earlier one (same name, same arguments, no new call in between): it is not run again and the earlier result comes back with this note; the next identical call ends the tool steps | `name`, `result` |
| `workspace.instructions` | Heading of the project's AGENTS.md files in the agent's system prompt | none |
| `workspace.rules` | Heading of the project's always-on rules | none |
| `workspace.index` | Heading of the index of rules and skills read on demand, and of the project's memory facts | none |
| `workspace.facts` | Heading of the project's memory facts in a request in which the model may call nothing | none |
| `workspace.sources` | Heading of the project's saved websites and external APIs, listed as information | none |
| `workspace.source_page` | Heading of a saved web page that `read_item` returns | `title`, `url`, `copied` |
| `workspace.source_website` | Heading of a saved website that `read_item` returns, above its pages | `name`, `url`, `note` |
| `workspace.source_api` | Heading of a saved external API that `read_item` returns: how to call it, above its endpoints | `name`, `url`, `note`, `methods`, `sign_in` |
| `workspace.call_api` | Description of `http_request`, which a chat gets for saved APIs when the `http-request` plugin is not installed | none |
| `workspace.read_source` | Added to the description of `read_item` when the project has sources | none |
| `workspace.read_source_hint` | In a chat's `<tools_hint>`, when the project has sources | none |
| `workspace.cut` | Note after an instruction file that did not fit whole | `name` |
| `workspace.cut_only` | The same note in a request in which the model may call nothing | none |
| `workspace.read_item_hint` | In a chat's `<tools_hint>`, when the project's index lists rules or skills | none |
| `workspace.read_item` | Description of the `read_item` tool | none |
| `workspace.remember` | Description of the `remember` tool, which proposes a fact for the project's memory (`.agents/memory/`) | none |
| `workspace.remember_refused` | The `remember` tool result in a headless run, where nobody can confirm a fact | none |
| `workspace.matched` | Heading of the `<context>` block of project items that fit the user's message | none |
| `workspace.matched_read` | In that block, the line for an item too long to add | `name` |
| `workspace.glob_rule` | Added to a tool result when a glob rule is for the file read or changed | `name`, `path` |
| `chat.notes_pinned` | Heading of the pinned notes in a chat's system prompt | none |
| `chat.notes_record` | Heading of the notes that travel with the current message | none |
| `chat.card` | The background request for a message's search card (its JSON keys are fixed by a grammar) | none |
| `chat.episode_summary` | The background request for the title and summary of an earlier part of a chat (its JSON keys are fixed by a grammar) | none |
| `chat.recall` | Heading of recalled messages of the chat (the `recall` result and the `<recall>` block) | none |
| `chat.recall_outline` | In the `<recall>` block, heading of the earlier topics not shown | none |
| `chat.recall_other_chats` | Heading of messages `recall` found in the user's other chats | none |
| `chat.recall_none` | The `recall` result when nothing earlier in the chat matches | `query` |
| `chat.recall_try_other_chats` | Added after `chat.recall_none` when other chats may be searched | none |
| `chat.recall_cross_chat_off` | The `recall` result for other chats when `cross_chat` is `deny` | none |
| `chat.task` | First line of the `<task>` block of the chat's open task | `stage`, `title` |
| `chat.task_files` | The line of the task's files in the `<task>` block | `files` |
| `chat.task_saved` | The `task_update` result after the task was saved | `goal`, `stage` |
| `chat.noted` | The chat `remember` result after a confirmed note was saved | `id` |
| `chat.noted_proposed` | The chat `remember` result after a proposed note was saved | `id` |
| `chat.noted_by_app` | The chat `remember` result when the App keeps the chat | `status` |
| `chat.recall_hint` | In `<tools_hint>`: earlier messages are not all shown; how to look them up | none |
| `chat.remember_hint` | In `<tools_hint>`: when `remember` is offered | none |
| `chat.task_hint` | In `<tools_hint>`: while a task is open | none |
| `chat.automation_hint` | In `<tools_hint>`: saved automations that fit the message, offered as tools | `automations` |
| `chat.no_memory` | A memory tool result in a chat that keeps no memory | none |
| `tools.guidance_only` | Around the instructions of a loaded tool that has no function (a skill), and the result when the model calls it anyway | `tool` |
| `tools.header` | Heading before the inline `<tools>` block | none |
| `tools.call_format` | How a model writes a `<tool_call>` block | none |
| `tools.call_format_hint` | In `<tools_hint>`, when the system prompt has no tool block: how to call a tool, and the tools callable now | `tools`, `workspace` |
| `tools.workspace` | Which folder tools run in | `folder` |
| `tools.hint` | Heading of the suggested tools sent with a message | none |
| `tools.hint_titles` | The line naming more installed tools | `titles` |
| `tools.hint_find` | In `<tools_hint>`: installed tools are not loaded; search them with `find_tools` | none |
| `tools.denied` | The tool result when the user did not allow a call and gave no reason | none |

The Engine adds no other instruction of its own. A chat request's own system prompt comes from the client and is not one of these.

## Response and field meanings

`prompts` holds one object per prompt: `id`, `description` (what it is for and what to keep when changing it), `variables` (the `{{name}}` values the Engine fills in), `text` (in use now) and `overridden` (true: the user's text, false: the default).

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| `-32010` / `prompt_not_read` | The configured prompt primary could not be read | Restore access to that store; retry the read after recovery |
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / typed params | Missing required fields, wrong JSON types or unknown fields | Correct the request against this page; do not retry the same invalid payload |
| `-32002` / principal | Required scope/owner/root authorization is absent | Inspect `error.data.needs`; use an authorized caller or permitted target |

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This sends the first request above.

```python
import json
import os
import requests

payload = {"jsonrpc": "2.0", "id": 1, "method": "prompts.list", "params": {}}
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=60,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = { jsonrpc: "2.0", id: 1, method: "prompts.list", params: {} };
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
const reply = JSON.parse(raw);
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

With files primary, overrides remain in `<CLUAIZ_HOME>/prompts/`. With a database
primary, text and history come from the Engine owner working-organisation record.
These are shared Engine instructions. An absent override selects the embedded default. Writes retain native copies
and use the configured primary, replicas and existing outbox. Reset clears
current text while retaining the newest20 replaced texts. A save error may
follow a successful native or primary write; it does not roll those writes back.


The list of ids is fixed by the Engine build; a client cannot add an id. A project folder cannot replace a prompt: only the user's Cluaiz home can, so a cloned repository cannot change the agent's own instructions.

- [`prompts.get`](prompts.get.md)
- [`prompts.set`](prompts.set.md)
- [`prompts.reset`](prompts.reset.md)

## Implementation reference

- [api/src/cep/methods/prompts.rs](../../../../../api/src/cep/methods/prompts.rs)
- [engine/core/src/prompts.rs](../../../../../engine/core/src/prompts.rs)
- [engine/core/prompts/](../../../../../engine/core/prompts/)
