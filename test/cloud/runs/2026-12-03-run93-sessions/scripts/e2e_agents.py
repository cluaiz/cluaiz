"""Agents inside a session, on a running Engine with a model (the owner's home, port 8000).
Makes one test session, two agents (one nested), runs them, checks the folders, deletes it all."""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check  # noqa: E402

MODEL = os.environ.get("AGENT_MODEL", "qwen3-4b-gguf-Q4_K_M")
s = "s_agents_" + uuid.uuid4().hex[:6]
cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": "Plan the reports database."}]})
cep("sessions.set_header", {"session_id": s, "title": "Agents test"})
folder = os.path.join(HOME, "memory", "sessions", s)

r = cep("agents.set", {"session_id": s, "name": "raman", "description": "CTO assistant", "role": "cto", "model": MODEL,
                       "instructions": "You are Raman, the CTO assistant. Always start your answer with the word RAMAN. Answer in one short sentence. /no_think"})
check("agent made", r["session_id"] == f"{s}/agents/raman" and os.path.isfile(os.path.join(folder, "agents", "raman", "AGENT.md")), r)
bad = cep("agents.set", {"session_id": s, "name": "ghost/inner", "instructions": "x"}, raw=True)
check("nested agent needs its outer agent", "error" in bad, bad)
r = cep("agents.set", {"session_id": s, "name": "raman/researcher", "description": "Finds facts", "model": MODEL,
                       "instructions": "You are a researcher. Always start your answer with the word RESEARCHER. One short sentence. /no_think"})
check("nested agent made inside raman", os.path.isfile(os.path.join(folder, "agents", "raman", "agents", "researcher", "AGENT.md")), r)
listed = cep("agents.list", {"session_id": s})
check("session lists its agent", [a["name"] for a in listed["agents"]] == ["raman"], listed)
inner = cep("agents.list", {"session_id": f"{s}/agents/raman"})
check("raman lists its own agent", [a["name"] for a in inner["agents"]] == ["researcher"], inner)

a1 = cep("agents.run", {"session_id": s, "name": "raman", "message": "Postgres or SQLite for reports with many users?", "max_tokens": 60})
print("raman:", a1["answer"][:120], a1["model"])
check("raman answered with its own system prompt", "RAMAN" in a1["answer"].upper(), a1)
a2 = cep("agents.run", {"session_id": s, "name": "raman", "message": "What did I ask you before? One line.", "max_tokens": 60})
print("raman 2:", a2["answer"][:120])
check("raman remembers its own conversation", any(w in a2["answer"].lower() for w in ("postgres", "sqlite", "report", "database")), a2)
a3 = cep("agents.run", {"session_id": s, "name": "raman/researcher", "message": "Name one fact about SQLite.", "max_tokens": 60})
print("researcher:", a3["answer"][:120])
check("nested agent answered", "RESEARCHER" in a3["answer"].upper(), a3)

h = cep("sessions.header", {"session_id": f"{s}/agents/raman"})
check("agent session is kind agent with its parent", h.get("kind") == "agent" and h.get("parent") == s and h.get("owner") == "u_owner", h)
ev = cep("sessions.events", {"session_id": s})
kinds = [(e["kind"], (e.get("author") or {})) for e in ev["events"]]
check("parent session records the runs with authors", ("agent.answered", {"agent": "raman", "model": a1["model"]}) in kinds and any(k == "agent.asked" for k, _ in kinds), kinds[-6:])
agent_ev = cep("sessions.events", {"session_id": f"{s}/agents/raman"})
roles = [e.get("role") for e in agent_ev["events"] if e["kind"] == "message"]
check("raman's own log has its messages", roles.count("assistant") == 2 and "system" in roles, roles)
tops = [x["id"] for x in cep("sessions.list", {"limit": 5000})["sessions"]]
check("agent sessions are not listed as top-level sessions", s in tops and not any(t.startswith(s + "/") for t in tops))
files = sorted(os.listdir(os.path.join(folder, "agents", "raman")))
print("raman folder:", files)

d = cep("agents.delete", {"session_id": s, "name": "raman/researcher"})
check("nested agent deleted", not os.path.exists(os.path.join(folder, "agents", "raman", "agents", "researcher")), d)
cep("sessions.delete", {"session_id": s})
check("deleting the session removes its agents", not os.path.exists(folder))
print("ALL DONE, failed:", check.failed)
