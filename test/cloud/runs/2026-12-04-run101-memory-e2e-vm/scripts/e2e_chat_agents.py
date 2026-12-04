"""Run 101 test 2: one chat with 2 agents and 1 nested agent through the Engine (isolated home, port 8011).
agent_run tool (poet), agents.run (researcher), agents.run on the nested agent (researcher/checker);
then the folder tree, authors, tool steps, agent events, activity and saved KV are checked."""
import glob, json, os, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402

MODEL = os.environ.get("MODEL", "qwen3-4b-gguf-Q4_K_M")
S = os.environ.get("SESSION", "s_e2e_agents_101")
root = os.path.join(HOME, "memory", "sessions", S)

def chat(text):
    body = {"model": MODEL, "session_id": S, "stream": False, "max_tokens": 1200, "messages": chat.history + [{"role": "user", "content": text}]}
    h = {"Content-Type": "application/json"}
    if token(): h["Authorization"] = "Bearer " + token()
    t = time.time()
    r = json.loads(urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), h), timeout=1800).read())
    a = r["choices"][0]["message"].get("content") or ""
    chat.history += [{"role": "user", "content": text}, {"role": "assistant", "content": a}]
    print(f"chat {time.time()-t:.1f}s ANSWER: {a[:300]!r}", flush=True)
    return a
chat.history = []

def events(s):
    out, frm = [], 1
    while True:
        r = cep("sessions.events", {"session_id": s, "from_seq": frm, "limit": 5000})
        out += r["events"]
        if not r.get("next_from_seq"): return out, r.get("skipped_lines")
        frm = r["next_from_seq"]

cep("agents.set", {"session_id": S, "name": "poet", "description": "Writes short poems on any topic", "instructions": "You are Poet. Answer only with a poem of four short lines.", "tools": "none"})
cep("agents.set", {"session_id": S, "name": "researcher", "description": "Answers factual questions in one sentence", "instructions": "You are Researcher. Answer in one short sentence.", "tools": "none"})
cep("agents.set", {"session_id": S + "/agents/researcher", "name": "checker", "description": "Checks a claim and says true or false", "instructions": "You are Checker. Answer only TRUE or FALSE and one reason.", "tools": "none"})
lst = cep("agents.list", {"session_id": S})
print("agents.list", json.dumps(lst)[:400])
chat("Use the agent_run tool to ask the agent poet for a poem about rain. Then show me its poem.")
r1 = cep("agents.run", {"session_id": S, "name": "researcher", "message": "What is the capital of France?"}); print("researcher:", json.dumps(r1)[:300])
r2 = cep("agents.run", {"session_id": S + "/agents/researcher", "name": "checker", "message": "Paris is the capital of France."}); print("checker:", json.dumps(r2)[:300])
check("agents.run researcher answered", bool(r1.get("answer", "").strip()), r1.get("session_id"))
check("agents.run nested checker answered", bool(r2.get("answer", "").strip()), r2.get("session_id"))
chat("Thanks. Say goodbye in three words.")

tree = sorted(os.path.relpath(p, root).replace(os.sep, "/") for p in glob.glob(root + "/**", recursive=True) if os.path.isfile(p))
print("TREE:\n  " + "\n  ".join(tree))
for f in ["session.json", "events.jsonl", "agents/poet/AGENT.md", "agents/poet/session.json", "agents/poet/events.jsonl",
          "agents/researcher/AGENT.md", "agents/researcher/events.jsonl", "agents/researcher/agents/checker/AGENT.md",
          "agents/researcher/agents/checker/events.jsonl"]:
    check("file " + f, os.path.isfile(os.path.join(root, f)))
check("ledger.json in the chat folder", os.path.isfile(os.path.join(root, "ledger.json")))
check("KV saved in the session folder (kv/)", any(t.startswith("kv/") for t in tree), [t for t in tree if "kv" in t])

evs, skipped = events(S)
kinds = [e.get("kind") for e in evs]
print("KINDS:", kinds)
check("author on every event of the chat", all(e.get("author") for e in evs), [e.get("seq") for e in evs if not e.get("author")])
for k in ["tool_call", "tool_result", "agent.asked", "agent.answered"]:
    check("kind " + k + " in the chat", k in kinds)
for sub in ["/agents/poet", "/agents/researcher", "/agents/researcher/agents/checker"]:
    e2, _ = events(S + sub)
    check(f"{sub}: own events, author on each", len(e2) >= 2 and all(x.get("author") for x in e2), len(e2))
day = cep("activity.day", {}); mon = cep("activity.month", {}); ov = cep("activity.overview", {})
for n, v in [("day", day), ("month", mon), ("overview", ov)]:
    print(f"activity.{n}:", json.dumps(v)[:500])
lines = day.get("lines", [])
check("activity.day has model_call lines for the session", any(l.get("kind") == "model_call" and l.get("session") == S for l in lines))
check("activity.day has agent_run lines", any(l.get("kind") == "agent_run" for l in lines))
check("activity.month and overview not empty", bool(mon) and bool(ov))
print("FAILED", check.failed)
