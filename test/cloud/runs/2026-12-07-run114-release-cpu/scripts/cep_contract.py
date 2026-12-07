"""Run 114: CEP contract, health and metrics against a running Engine (isolated home, port 8011).
Checks: /health and /metrics; rpc.discover lists the same methods as docs/api/cep/openrpc.json; JSON-RPC
errors (parse, unknown method, missing params, batch); every method refuses an unknown top-level parameter
with -32602 before any side effect; every read method answers its own documented example with a result or
a typed error (never -32603 internal, never a dropped connection) and the server stays up; sessions
lifecycle (create, put, messages, page, search, export, import, header, delete).
Usage: python3 cep_contract.py <home> <openrpc.json>"""
import json
import os
import sys
import urllib.error
import urllib.request

HOME, OPENRPC = sys.argv[1], sys.argv[2]
BASE = "http://127.0.0.1:8011"
TOKEN = open(os.path.join(HOME, "session.token")).read().strip()
FAILS = []


def check(name, ok, detail=""):
    if not ok:
        FAILS.append(name)
    print(("PASS " if ok else "FAIL ") + name + (f"  [{str(detail)[:300]}]" if detail != "" else ""), flush=True)


def http(path, body=None, raw=None, token=TOKEN):
    h = {"Content-Type": "application/json"}
    if token:
        h["Authorization"] = "Bearer " + token
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    r = urllib.request.Request(BASE + path, data=data, headers=h, method="POST" if data is not None else "GET")
    try:
        with urllib.request.urlopen(r, timeout=120) as resp:
            return resp.status, resp.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


def cep(method, params=None):
    s, b = http("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params if params is not None else {}})
    return s, json.loads(b or b"null")


def res(method, params=None):
    s, r = cep(method, params)
    if "error" in r:
        raise RuntimeError(f"{method}: {json.dumps(r['error'])[:300]}")
    return r["result"]


# Health and metrics
s, b = http("/health")
check("GET /health 200", s == 200, b[:200])
s, b = http("/metrics")
text = b.decode(errors="replace")
check("GET /metrics 200 with Prometheus lines", s == 200 and "# TYPE" in text, f"{s} {len(text)} bytes, {text.count('# TYPE')} TYPE lines")
s, b = http("/metrics", token="")
print("INFO /metrics without a token:", s)
s, b = http("/v1/models")
check("GET /v1/models 200", s == 200, b[:150])

# JSON-RPC envelope errors
s, b = http("/v1/cep", raw=b"{not json")
r = json.loads(b or b"null")
check("parse error -32700", isinstance(r, dict) and r.get("error", {}).get("code") == -32700, (s, b[:200]))
s, r = cep("nope.nothing")
check("unknown method -32601", r.get("error", {}).get("code") == -32601, r)
s, r = cep("sessions.messages", {})
check("missing required param -32602", r.get("error", {}).get("code") == -32602, r)
s, b = http("/v1/cep", [{"jsonrpc": "2.0", "id": 1, "method": "system.info", "params": {}},
                        {"jsonrpc": "2.0", "id": 2, "method": "users.me", "params": {}}])
print("INFO batch request:", s, b[:200])

# Discover vs docs
live = res("rpc.discover")
live_names = sorted(m["name"] for m in live["methods"])
docs = json.load(open(OPENRPC))["methods"]
auto_dir = os.path.join(os.path.dirname(OPENRPC), "..", "..", "automation", "methods")
auto_names = [f[:-3] for f in os.listdir(auto_dir) if f.startswith("automations.") and f.endswith(".md")]
doc_names = sorted([m["name"] for m in docs] + auto_names)
print(f"INFO docs: {len(docs)} in openrpc.json + {len(auto_names)} automations.* pages in docs/automation/methods")
check("rpc.discover methods == documented methods (openrpc.json + docs/automation/methods)", live_names == doc_names,
      f"live {len(live_names)}, docs {len(doc_names)}, only live {sorted(set(live_names) - set(doc_names))}, only docs {sorted(set(doc_names) - set(live_names))}")

# Unknown parameter refused by every method
bad = []
for name in live_names:
    s, r = cep(name, {"zz_unknown_param_run114": 1})
    if (r or {}).get("error", {}).get("code") != -32602:
        bad.append((name, s, json.dumps(r)[:160]))
check(f"unknown parameter -> -32602 on all {len(live_names)} methods", not bad, bad[:10])

# Every read method with its own documented example
SKIP = {"fs.choose_folder", "fs.pick_folder", "tools.open_file", "tasks.result", "audio.run"}
internal, dropped, typed, ok = [], [], 0, 0
for m in docs:
    x = m["x-cep"]
    if x["scope"] != "read" or m["name"] in SKIP:
        continue
    params = {p["name"]: p["value"] for p in (m["examples"][0]["params"] if m.get("examples") else [])}
    try:
        s, r = cep(m["name"], params)
    except Exception as ex:
        dropped.append((m["name"], str(ex)[:120]))
        continue
    if "error" in r:
        if r["error"].get("code") == -32603 or s >= 500:
            internal.append((m["name"], s, json.dumps(r["error"])[:200]))
        else:
            typed += 1
    else:
        ok += 1
check("read methods with documented examples: no internal error", not internal, internal)
check("read methods with documented examples: no dropped connection", not dropped, dropped)
print(f"INFO read examples: {ok} results, {typed} typed errors (example ids that do not exist here)")
s, b = http("/health")
check("server still healthy after the sweep", s == 200)

# Sessions lifecycle
sid = res("sessions.create", {"title": "run114 sessions"})["id"]
msgs = [{"id": f"m{i}", "sender": "user" if i % 2 == 0 else "ai", "text": f"message {i} about the deploy port 8011" if i == 3 else f"message {i}"} for i in range(10)]
res("sessions.put_messages", {"session_id": sid, "messages": msgs})
m = res("sessions.messages", {"session_id": sid})
got = m.get("messages", m) if isinstance(m, dict) else m
check("sessions.messages returns the 10 messages", len(got) == 10, len(got))
res("sessions.put_messages", {"session_id": sid, "messages": msgs[:3]})
m2 = res("sessions.messages", {"session_id": sid})
check("putting the same message ids again does not duplicate", len(m2.get("messages", m2)) == 10, len(m2.get("messages", m2)))
p = res("sessions.page", {"session_id": sid, "limit": 4})
print("INFO sessions.page keys:", list(p)[:8])
sr = res("sessions.search", {"session_id": sid, "query": "deploy port"})
print("INFO sessions.search over plain messages (no cards, embeddings off):", json.dumps(sr)[:200])
res("sessions.set_header", {"session_id": sid, "title": "renamed run114"})
h = res("sessions.header", {"session_id": sid})
check("sessions.set_header -> header title", "renamed run114" in json.dumps(h), json.dumps(h)[:200])
lst = res("sessions.list", {})
check("sessions.list has the session", sid in json.dumps(lst))
ex = res("sessions.export", {"session_id": sid})
events = ex.get("events", [])
check("sessions.export has events", len(events) >= 10, len(events))
sid2 = res("sessions.create", {"title": "run114 import"})["id"]
s, r = cep("sessions.import", {"session_id": sid2, "events": events})
imp = res("sessions.messages", {"session_id": sid2}) if "error" not in r else {"messages": []}
check("sessions.import into a new session gives the same 10 messages", len(imp.get("messages", imp)) == 10, (json.dumps(r)[:200], len(imp.get("messages", imp))))
res("sessions.delete", {"session_id": sid2})
s, r = cep("sessions.messages", {"session_id": sid2})
check("deleted session is gone", "error" in r, json.dumps(r)[:200])
res("sessions.delete", {"session_id": sid})
print(f"RESULT {len(FAILS)} failed: {FAILS}")
sys.exit(len(FAILS))
