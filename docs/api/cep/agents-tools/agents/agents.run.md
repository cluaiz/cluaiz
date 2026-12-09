---
method: "agents.run"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "Sends an agent a message: it answers in its own conversation, with its AGENT.md as the system prompt after the organisation's and the session's rules; the run is recorded in the session"
scope: "exec"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "max_tokens"
    type: "integer | null"
    req: false
    desc: "Most tokens of the answer"
    example: null
  - name: "message"
    type: "string"
    req: true
    desc: "What the agent is asked"
    example: "Which database for the reports?"
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher`"
    example: "raman"
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the agent is in"
    example: "s1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.run",
    "params": {
      "message": "Which database for the reports?",
      "name": "raman",
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "answer": "Postgres: the reports need joins.",
      "model": "qwen3-4b-gguf-Q4_K_M",
      "name": "raman",
      "session_id": "s1/agents/raman",
      "usage": {
        "completion_tokens": 9,
        "prompt_tokens": 210
      }
    }
  }
errors:
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
---

# agents.run

Sends an agent a message. The agent answers in its own conversation: the system prompt is the organisation's rules, then the session's `AGENTS.md`, then the agent's `AGENT.md`; its earlier messages come from its own log. Its `model` is used when set. The parent session records `agent.asked` and `agent.answered` events with their authors, and one `agent_run` activity line (agent, model, time in ms) is written.

The organisation part comes from its configured primary. A failed primary read
stops the run before sending a prompt to the model; it does not silently omit
those instructions. The session's local `AGENTS.md` still follows it.

The model of a chat can do the same itself: when the request's `session_id` has agents, the chat offers the function `agent_run` (`name`, `message`) with each agent's name and description. Its question is written by `main` (or, inside an agent's own conversation, by that agent) with the model; a strict approval mode asks before the call. Agents nested more than four deep are not offered it.
