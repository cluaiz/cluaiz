"""Run 101 (extra): sessions.create makes the id, through the Engine (isolated home, port 8011).
Also records what happens today when a client sends its own id (chat request, put_messages, agents.set)."""
import json, os, re, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check  # noqa: E402
MODEL = os.environ.get("MODEL", "qwen3-4b-gguf-Q4_K_M")
folder = lambda s: os.path.join(HOME, "memory", "sessions", *s.split("/"))  # noqa: E731
SHAPE = re.compile(r"^s_\d{8}_\d{6}_[a-z0-9]{4}$")

a = cep("sessions.create", {}); print("create {}:", a)
b = cep("sessions.create", {"title": "Report", "project_id": "office", "kind": "run"}); print("create with fields:", b)
check("id has the shape s_<date>_<time>_<4>", bool(SHAPE.match(a["id"])) and bool(SHAPE.match(b["id"])), [a["id"], b["id"]])
check("two creates give two ids", a["id"] != b["id"])
check("header: owner, org, kind chat by default", a.get("owner") == "u_owner" and a.get("org_id") == "org_u_owner" and a.get("kind") == "chat", a)
check("header: title, project, kind run kept", b.get("title") == "Report" and b.get("project_id") == "office" and b.get("kind") == "run", b)
check("session.json written in its own folder", os.path.isfile(os.path.join(folder(a["id"]), "session.json")))
check("listed by sessions.list", a["id"] in [s["id"] for s in cep("sessions.list", {})["sessions"]])
for bad in [{"share": "everyone"}, {"kind": "agent"}, {"org_id": "org_not_mine"}, {"session_id": "mine"}]:
    r = cep("sessions.create", bad, raw=True)
    check(f"refused: {bad}", "error" in r, json.dumps(r.get("error"))[:200])
body = {"model": MODEL, "session_id": a["id"], "stream": False, "max_tokens": 20, "messages": [{"role": "user", "content": "Say hi."}]}
urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"}), timeout=900).read()
ev = cep("sessions.events", {"session_id": a["id"]})
check("a chat request with the created id logs into that session", ev["total"] >= 2, ev["total"])
# What a client-made id does today (reported, not refused)
body["session_id"] = "client_made_1"
urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"}), timeout=900).read()
print("FINDING chat request with client id 'client_made_1' made a folder:", os.path.isdir(folder("client_made_1")))
cep("sessions.put_messages", {"session_id": "client_made_2", "messages": [{"id": "m1", "sender": "user", "text": "hi"}]})
print("FINDING sessions.put_messages with client id 'client_made_2' made a folder:", os.path.isdir(folder("client_made_2")))
cep("agents.set", {"session_id": "client_made_3", "name": "helper", "description": "Helps", "instructions": "Help.", "tools": "none"})
print("FINDING agents.set with client parent id 'client_made_3' made folders:", os.path.isdir(folder("client_made_3/agents/helper")))
print("FAILED", check.failed)
