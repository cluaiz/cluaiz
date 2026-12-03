---
method: "agents.get"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "One agent of a session: its AGENT.md fields and system prompt"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher` for an agent inside another"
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
    "method": "agents.get",
    "params": {
      "name": "raman",
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "description": "CTO assistant",
      "instructions": "You are Raman, the CTO assistant. Answer short.",
      "model": "qwen3-4b-gguf-Q4_K_M",
      "name": "raman",
      "role": "cto",
      "session_id": "s1/agents/raman"
    }
  }
errors:
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
---

# agents.get

Returns one agent of a session: the fields of its `AGENT.md` (name, description, role, model, tools, skills, agents) and its system prompt (`instructions`).
