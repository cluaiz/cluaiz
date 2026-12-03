---
method: "agents.list"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "The agents of a session (or of an agent, for its own agents)"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session (or an agent's session, for its own agents)"
    example: "s1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.list",
    "params": {
      "session_id": "s1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "agents": [
        {
          "description": "CTO assistant",
          "instructions": "You are Raman, the CTO assistant. Answer short.",
          "model": "qwen3-4b-gguf-Q4_K_M",
          "name": "raman",
          "role": "cto",
          "session_id": "s1/agents/raman"
        }
      ]
    }
  }
errors: []
---

# agents.list

Lists the agents of a session. An agent's own session (`<session>/agents/<name>`) lists the agents inside that agent, so nested agents are read one level at a time.
