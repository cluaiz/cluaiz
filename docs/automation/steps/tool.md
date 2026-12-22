<!-- name: Step tool: an installed tool
description: The tool step: runs one function of an installed MCP server, plugin or skill through tools.call. -->

# `tool`: run an installed tool

Runs one function of an installed MCP server, plugin or skill, through the Engine's `tools.call`.

```yaml
- id: issue
  tool: mcp:github/create_issue
  with:
    repo: "${{ inputs.repo }}"
    title: "Nightly build failed"
    body: "${{ steps.log.output }}"
```

```mermaid
flowchart LR
    W["with"] --> CHK{"matches the tool's<br/>input schema?"}
    CHK -- no --> INV["failed: invalid_input"]
    CHK -- yes --> PERM{"tool in permissions.tools?"}
    PERM -- no --> NP["failed: permission"]
    PERM -- yes --> AP{"tool needs approval?"}
    AP -- yes --> WAIT["run waits for the owner"] --> CALL
    AP -- no --> CALL["tools.call"]
    CALL --> MCP["MCP server"]
    CALL --> PLG["plugin"]
    CALL --> SKL["skill"]
    MCP --> OUT["output: structured, JSON, text or files"]
    PLG --> OUT
    SKL --> OUT
```

## Fields

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `tool` | string | Yes | The tool's name, see [Names](#names) |
| `with` | object | No | The function's arguments. Must match its input schema |
| `settings` | object | No | Values for the tool's settings, for this call only. See [Settings](#settings) |
| Common fields | | | See [Steps](README.md#fields-every-step-may-have) |

## Names

| Form | Example | Runs |
| --- | --- | --- |
| `mcp:<server>/<tool>` | `mcp:github/create_issue` | A tool of an installed MCP server |
| `plugin:<name>/<function>` | `plugin:pdf/extract_text` | An exported function of an installed plugin |
| `plugin:<name>` | `plugin:pdf` | The plugin's default function |
| `skill:<name>` | `skill:code-review` | The skill's instructions (its `SKILL.md`) as text; useful as input to an `ask` step |

`automations.nodes` lists the names on this Engine, with each input and output schema. A tool that is
not installed is a validation error (`unknown_node`), and `automations.draft` suggests where to get it.

## Input

`with` is checked against the function's input schema before the call (`invalid_input` when it does
not match: a missing required field, a wrong type). Fields the schema does not list are refused when
the schema says `additionalProperties: false`, and passed on otherwise.

## Settings

A tool names the values it reads (API keys, addresses) in its `env`; `tools.get_settings` lists them
as `user_settings`. Usually the user saves them once in Tools. `settings` gives them for one call:

```yaml
- id: search
  tool: plugin:web-search/search
  with: { query: "${{ inputs.topic }}" }
  settings: { TAVILY_API_KEY: env:SHOP_TAVILY_KEY }
```

- `env:NAME` is the secret `NAME`, from the Engine's environment, as for a webhook's secret; name it
  in the automation's `secrets`. Any other value is used as written (references allowed). A value
  that becomes `env:NAME` from a reference (an input, a webhook body) reads only a name in
  `secrets` too; any other name fails the step with `permission`.
- The step sends them to `tools.call` as `settings`. They come before the environment and the saved
  values, for this call only; a name the tool does not list fails the step with `invalid_input`.
- A plugin and a script tool get them for this call. An MCP server reads its settings when it
  starts, so a call with `settings` gets a server of its own, started with them and stopped after
  the answer, also when the step times out or the run is cancelled; the server other calls use
  keeps its usual values.
- The values are not written into the step's record.

## Output

| The tool answers | `steps.<id>.output` is |
| --- | --- |
| MCP `structuredContent` | That object |
| One text item that is valid JSON | The parsed JSON |
| Text items | Their text, joined with new lines |
| Images, audio or embedded files | A list of [file references](../references.md#file-references), written to the run's folder |
| A plugin's JSON answer | The JSON |
| A skill | `{ name, description, text }` |

An MCP answer with `isError: true` fails the step with kind `tool`, and the tool's text as message.

## Errors

| Kind | When |
| --- | --- |
| `invalid_input` | `with` does not match the input schema |
| `tool` | The tool answered with an error |
| `permission` | The tool is not in `permissions.tools`, or it reaches a folder or host the automation does not allow |
| `approval_rejected` | The tool needs approval (it is destructive, or its settings say so) and the person said no |
| `timeout` | Longer than `timeout` (default `10m`) |
| `network` | An MCP server over HTTP could not be reached |

Retry `network` and `timeout`, not `tool`, unless the tool's errors are known to be passing.

## Approvals

A tool marked destructive, or one the owner set to "ask", waits for approval as it does in a chat;
the run is `waiting` meanwhile. An `approve_before` on the step asks first, with your own question.
