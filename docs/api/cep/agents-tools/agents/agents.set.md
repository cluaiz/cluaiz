---
method: "agents.set"
transport: "POST /v1/cep"
category: "agents-tools"
category_title: "Agents, MCP & Tools"
group: "agents"
summary: "Makes an agent in a session, or changes the fields sent; its conversation is a session inside the session"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "agents"
    type: "array | null"
    req: false
    desc: "Agents of the same session it may call"
    example: null
  - name: "description"
    type: "string | null"
    req: false
    desc: "What it does, in one line (the main agent reads it to pick an agent)"
    example: "CTO assistant"
  - name: "instructions"
    type: "string | null"
    req: false
    desc: "The system prompt (\"You are Raman, the CTO assistant …\")"
    example: "You are Raman, the CTO assistant. Answer short."
  - name: "model"
    type: "string | null"
    req: false
    desc: "Installed model id or `<provider>/<model>`; empty: the model of the request that runs it"
    example: null
  - name: "name"
    type: "string"
    req: true
    desc: "The agent: its name, or `raman/researcher` for an agent inside another (made when new)"
    example: "raman"
  - name: "role"
    type: "string | null"
    req: false
    desc: "A short job label kept in the agent's AGENT.md (`cto`); empty removes it"
    example: null
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the agent is in"
    example: "s1"
  - name: "skills"
    type: "array | null"
    req: false
    desc: "Skill names kept in the agent's AGENT.md and returned by `agents.get`"
    example: null
  - name: "tools"
    type: "any"
    req: false
    desc: "`\"all\"` (default), `\"none\"`, or a list of tool ids"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "agents.set",
    "params": {
      "description": "CTO assistant",
      "instructions": "You are Raman, the CTO assistant. Answer short.",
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
  - code: -32602
    type: "invalid_params"
    when: "The name is not valid, or a new agent has no instructions"
  - code: -32004
    type: "session_not_found"
    when: "No session with this id: make one with sessions.create"
---

# agents.set

Makes an agent in a session, or changes the fields sent. The agent is a folder in the session, `agents/<name>/`, with its `AGENT.md` and its own conversation (a session of kind `agent`, owned like its parent). `name: "raman/researcher"` makes an agent inside `raman`. Agents exist only inside sessions.
