---
method: "system.terminal_input"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "system"
summary: "Sends keys to a command the caller started with `system.exec` and `interactive`"
scope: "admin"
execution: "sync"
mcp: false
owner_only: false
destructive: true
idempotent: false
params:
  - name: "data"
    type: "string"
    req: true
    desc: ""
    example: "y\r"
  - name: "task_id"
    type: "string"
    req: true
    desc: ""
    example: "task-example"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "system.terminal_input",
    "params": {
      "data": "y\r",
      "task_id": "task-example"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "accepted": true
    }
  }
errors:
  - code: -32002
    type: "forbidden"
    when: "`exec.allow_shell` was switched off since the command started"
  - code: -32004
    type: "task_not_found"
    when: "No such task of this caller"
  - code: -32602
    type: "invalid_params"
    when: "Empty input or over 8192 bytes, or the command has ended or takes no keys"
  - code: -32010
    type: "input_busy"
    when: "The program does not read its input; nothing was sent"
---

# system.terminal_input

Sends keys to a command that was started with [`system.exec`](system.exec.md), `background` and `interactive`: an answer to a question, Enter, Ctrl+C.

## How it works

1. `exec.allow_shell` must still be on, and the task must be the caller's own and still running
2. The text goes to the terminal of the command as it is. `\r` is Enter, `\u0003` is Ctrl+C
3. The answer says that the input was taken, not that the program read it. What the program prints comes with [`tasks.get`](../tasks/tasks.get.md)

One call is one packet of 1 to 8,192 bytes. Do not send a packet again after a lost answer: the program could get it twice. The audit log names a refused packet; a packet that was taken is not logged, so passwords typed into a program do not get there.

## Parameters

| Parameter | Type | Required | Meaning |
|---|---|---|---|
| `task_id` | string | Yes | The task that `system.exec` answered with |
| `data` | string | Yes | The keys, 1 to 8,192 bytes |

Unknown parameters are rejected.

## Request example

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "system.terminal_input",
  "params": {
    "task_id": "task-example",
    "data": "y\r"
  }
}
```

## Errors and recovery

| Code | Meaning | Recovery |
|---|---|---|
| `-32002` / `forbidden` | `exec.allow_shell` was switched off since the command started | The owner decides about the setting; `tasks.cancel` still ends the command |
| `-32004` / `task_not_found` | No such task of this caller | Read the task id from the answer of `system.exec` |
| `-32602` / `invalid_params` | Empty or too long input, or the command has ended or takes no keys | Read the state with `tasks.get` |
| `-32010` / `input_busy` | The program does not read its input; nothing was sent | Wait and send again |

## Implementation reference

- [api/src/cep/methods/system_exec/keyboard.rs](../../../../../api/src/cep/methods/system_exec/keyboard.rs)
- [api/src/cep/methods/system_exec/interactive_pty.rs](../../../../../api/src/cep/methods/system_exec/interactive_pty.rs)
