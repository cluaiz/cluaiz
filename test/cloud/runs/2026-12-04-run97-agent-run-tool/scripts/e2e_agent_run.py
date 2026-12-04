"""agent_run tool: the main model gives a task to a session's agent (isolated home, port 8011).
Makes agent `poet` in a new session, asks the main model to hand it a task, then checks the session's
events (agent.asked by main, agent.answered by poet), the agent's own session and the activity line."""
import glob
import json
import os
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402

check.failed = 0
MODEL = os.environ.get("MODEL", "qwen3-4b-gguf-Q4_K_M")
SESSION = "s_agentrun_" + str(int(time.time()))

cep("agents.set", {"session_id": SESSION, "name": "poet", "description": "Writes short poems on any topic",
                   "instructions": "You are Poet. Answer only with a poem of four short lines.", "tools": "none"})
body = {"model": MODEL, "session_id": SESSION, "stream": False, "max_tokens": 1500,
        "messages": [{"role": "user", "content": "Use the agent_run tool to ask the agent poet for a poem about rain. Then show me its poem."}]}
headers = {"Content-Type": "application/json"}
if token():
    headers["Authorization"] = "Bearer " + token()
req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), headers)
started = time.time()
reply = json.loads(urllib.request.urlopen(req, timeout=1200).read())
print("seconds", round(time.time() - started, 1))
answer = reply["choices"][0]["message"].get("content") or ""
print("ANSWER:", answer[:800])

events = cep("sessions.events", {"session_id": SESSION}) if True else None
evs = events.get("events", events) if isinstance(events, dict) else events
kinds = [(e.get("kind"), e.get("author")) for e in evs]
print("EVENTS:", json.dumps(kinds)[:1500])
asked = [e for e in evs if e.get("kind") == "agent.asked"]
said = [e for e in evs if e.get("kind") == "agent.answered"]
check("agent.asked in the session, author main + model", bool(asked) and asked[0].get("author", {}).get("agent") == "main", asked[:1])
check("agent.answered in the session, author poet", bool(said) and said[0].get("author", {}).get("agent") == "poet", said[:1])
check("poet's answer is not empty", bool(said) and len(said[0].get("text", "").strip()) > 0)
agent_events = cep("sessions.events", {"session_id": SESSION + "/agents/poet"})
aevs = agent_events.get("events", agent_events) if isinstance(agent_events, dict) else agent_events
check("the agent's own session has its conversation", len(aevs) >= 2, len(aevs))
lines = []
for f in glob.glob(os.path.join(HOME, "memory", "activity", "*", "*.jsonl")):
    lines += [json.loads(l) for l in open(f, encoding="utf-8") if l.strip()]
runs = [l for l in lines if l.get("kind") == "agent_run" and l.get("session") == SESSION]
check("activity agent_run line", len(runs) == 1, runs)
print("FAILED", check.failed)
