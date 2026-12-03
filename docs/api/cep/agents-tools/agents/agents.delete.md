---
method: "agents.delete"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "Deletes an agent: its AGENT.md, its conversation and the agents inside it"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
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
    "method": "agents.delete",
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
      "deleted": "s1/agents/raman"
    }
  }
errors:
  - code: -32004
    type: "agent_not_found"
    when: "No such agent in the session"
---

# agents.delete

Deletes an agent with its conversation and every agent inside it. Deleting the session deletes all of its agents.
