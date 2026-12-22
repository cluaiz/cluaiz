<!-- name: Step agent: a model with tool rounds
description: The agent step: a model that may call tools for several rounds before it answers. -->

# `agent`: a model with several rounds of tools

Like [`ask`](ask.md), but the model may call tools, read their results and call more, for up to
`max_turns` rounds, before it answers. Use it when the steps are not known in advance; use fixed
steps when they are, since fixed steps are faster and the same every time.

```yaml
- id: fix
  agent: "Find why the nightly build failed and write a short report with the likely cause."
  with: { log: "${{ steps.log.output }}" }
  tools: ["mcp:github/get_file", "mcp:github/search_code", "plugin:git/log"]
  max_turns: 12
  output_schema:
    type: object
    properties: { cause: { type: string }, files: { type: array, items: { type: string } } }
    required: [cause]
```

```mermaid
flowchart TD
    START["instruction, data, tool schemas"] --> M["model"]
    M --> D{"calls tools?"}
    D -- yes --> T["run the calls<br/>approvals when needed"]
    T --> R["results back to the model"]
    R --> LIM{"max_turns reached<br/>or stop_when true?"}
    LIM -- no --> M
    LIM -- yes --> FIN["ask for the final answer"]
    D -- no --> ANS["final answer"]
    FIN --> ANS
    ANS --> OUT["output, checked against output_schema"]
```

## Fields

All fields of [`ask`](ask.md) (with `agent` in place of `ask` as the instruction), and:

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `tools` | list |, (required) | Tools the agent may call |
| `max_turns` | integer | `10` | Most rounds of tool calls. At the limit the agent is asked for its final answer |
| `tool_search` | boolean | `false` | Let the agent find other installed tools that `permissions.tools` allows, with the chat's own tool search. See [Tool search](#tool-search) |
| `stop_when` | expression | - | Checked after each round with `round` (`{ index, calls, results }`); true stops the agent and asks for its answer |

`session` and `attachments` work as in [`ask`](ask.md#a-chat-session): the step's message, each tool
call with its result (as tool steps) and the final answer are added to the chat, and the files go
with the step's message.

## Tool search

With `tool_search: true`, before the first round the Engine's tool search (`tools.discover`, the
search the chat uses to suggest installed tools) looks for tools that fit the instruction. The
functions of its best 3 matches are added to `tools`, each only when `permissions.tools` allows it.
A found tool that reaches the network is left out when the automation gets outside content and the
step has no `allow_untrusted`, since it would let a step send data out without the owner's
approval. Found tools are called as named tools are, so `tool_search` asks for the scope `exec` in
`permissions.scopes`. In a dry run, a found or named tool that may change something is not called,
as in [`ask`](ask.md#tools-inside-ask). The record keeps what was found and what was left out, with the reason:

```json
"tool_search": { "found": ["plugin:notes/find"], "left_out": [{ "tool": "plugin:notes/delete", "why": "not in permissions.tools" }] }
```

## How it runs

1. The model gets the instruction, the data and the tools' schemas.
2. Each round, it calls one or more tools. Calls that need approval wait for it; the run is
   `waiting` meanwhile.
3. Results go back to the model. Long results are shortened to fit the context, with a note.
4. When the model answers without calling a tool, or `max_turns` is reached, the answer is the
   output (checked against `output_schema`, as in `ask`).

## Record

The step's record keeps every round: the calls, their inputs and results, tokens and time.
`automations.run_get` shows them, so an agent's choices can be read afterwards.

## Output and errors

As [`ask`](ask.md), plus:

| Kind | When |
| --- | --- |
| `limit` | `max_turns` reached and the model gave no usable answer when asked |
| `tool` | A tool failed and the model could not go on (a single failed call is given to the model as a result, not an error) |

Default `timeout`: `30m`.
