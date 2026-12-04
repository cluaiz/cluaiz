# Run 97: `agent_run`, the main model gives a task to a session's agent

Date: 2026-12-04. Machine: Windows 11 laptop, debug build (`cargo build -p cmd`), model Qwen3-4B
Q4_K_M (local), isolated `CLUAIZ_HOME` on port 8011 with a one-entry model registry.

## What changed

- A chat whose `session_id` has agents (`agents.set`) offers the model the function `agent_run`
  (`name` from the session's agents, `message`); the description lists each agent with its
  description. Not offered to small models (`small_model_tools`) or more than four agents deep.
- The call runs the agent through the same code as CEP `agents.run` (now one function,
  `cep::methods::agents::run`): its own conversation, its `AGENT.md` after the org's and session's
  rules. The parent session gets `agent.asked` (author: `main` with the asking model, or the agent
  whose conversation it is) and `agent.answered` (author: the agent). One `agent_run` activity line,
  now with `ms`. A strict approval mode asks before the call.

## Results

| Test | Result |
| --- | --- |
| `scripts/e2e_agent_run.py`: agent `poet` in a new session, user asks the main model to have poet write a poem about rain | 52.2 s; the model called `agent_run`, poet answered with four lines, the main answer shows them; session events `agent.asked` {agent: main, model} and `agent.answered` {agent: poet, model}, then `tool_call` / `tool_result` / `message`; poet's own session has 3 events; one `agent_run` activity line (27,029 ms). 5 PASS, 0 FAIL (`e2e_agent_run.out`). The first run had one FAIL from the script reading the event text from the wrong field; fixed in the script, rerun clean |
| CEP `agents.run` after the refactor (`cep_agents_run.out`) | answered; `agent.asked` by the user, `agent.answered` by poet |
| `cargo test -p cluaiz-api --lib` | 114 passed, 1 ignored (2 new: `agent_tool`) |

Rerun: start `cluaiz serve` with `CLUAIZ_HOME=<test home> CLUAIZ_PORT=8011`, then
`CLUAIZ_HOME=<test home> python scripts/e2e_agent_run.py`.

## Not done

- A cloud model calling `agent_run`; an agent calling its own nested agent live (unit test only for
  the depth limit and the asker name).
