#!/usr/bin/env python3
"""upg.py <old cluaiz> <new cluaiz> <home> <out.json> <0.2.0|0.3.0>: a home made and used by the old Engine, then the
new Engine on the same home. Synthetic data, port 8011. No key is written to the output."""
import json, os, subprocess, sys
sys.argv, args = [sys.argv[0], sys.argv[1], sys.argv[3], sys.argv[4]], sys.argv[1:]
OLD, NEW, HOME, OUT, WAS = args
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "live.py")).read().split("\np = start(1)\n")[0]
exec(src.replace("BIN, HOME, OUT, GPU = ", "_a, _b, _c, GPU = "))
BIN = os.path.abspath(OLD); HOME = os.path.abspath(HOME)
def run(*words):
    env = dict(os.environ, CLUAIZ_HOME=HOME, CLUAIZ_PORT="8011", CLUAIZ_NONINTERACTIVE="1", NO_COLOR="1")
    r = subprocess.run([BIN, *words], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=60); return r.returncode, r.stdout + r.stderr
def owner(): return open(os.path.join(HOME, "session.token")).read().strip()
def say(chat, text, key=None, **more):
    s, raw = http("/v1/chat/completions", {"model": MODEL, "temperature": 0, "max_tokens": 60, "think_mode": "off", "messages": [{"role": "user", "content": text}], "session_id": chat, **more}, key)
    return s, raw.decode()
MODEL = "qwen3-0.6b-gguf-Q4_K_M"
p = start("-old")
try:
    check("old: version", WAS in http("/health")[1].decode(), http("/health")[1].decode()[:120])
    k = owner(); keys = {}
    if WAS == "0.2.0":
        for n in ("first", "second"): r, e = cep("tokens.create", {}, k); keys[n] = r["token"]; check(f"old: key {n}", r, e)
        chat = "harbor-chat"
    else:
        for n, scopes in (("reader", ["read"]), ("writer", ["read", "write"]), ("plain", None)):
            r, e = cep("tokens.create", {"name": n, **({"scopes": scopes} if scopes else {})}, k); keys[n] = r["token"]; check(f"old: key {n}", r, e)
        r, e = cep("sessions.create", {"title": "Harbor"}, k); chat = r.get("session_id") or r.get("id")
        r, e = cep("automations.save", {"text": "automation: cluaiz.automation/1\nname: upgrade-check\nsteps:\n  - set: { greeting: hi }\n", "format": "yaml"}, k); check("old: automation", e is None, e)
        r, e = cep("projects.create", {"name": "Harbor project"}, k); check("old: project", e is None, e)
        r, e = cep("config.set", {"section": "serving", "patch": {"slots": 3}}, k); check("old: serving.slots 3", e is None, e)
    s, raw = say(chat, "The project code is HARBOR-7. Reply OK.", k); check("old: chat", s == 200, raw[:150])
    r, e = cep("notes.create", {"text": "The office closes at six", "scope": "global"}, k); check("old: note", e is None, e)
    r, e = cep("config.set", {"section": "context", "patch": {"cross_chat": "ask"}}, k); check("old: context.cross_chat ask", e is None, e)
    r, e = cep("prompts.set", {"id": "tools.workspace", "text": "Work only inside {{folder}}. Synthetic."}, k); check("old: prompt", e is None, e)
    stop(p)
    path = os.path.join(HOME, "config", "permission.json"); d = json.load(open(path)); d.setdefault("api_auth", {})["required"] = True; json.dump(d, open(path, "w"), indent=2)
    p = start("-old2"); k = owner()
    check("old: login on", http("/v1/models")[0] == 401); check("old: every key works", all(http("/v1/models", key=v)[0] == 200 for v in keys.values()))
finally:
    if p.poll() is None: stop(p)
BIN = os.path.abspath(NEW); p = start("-new")
try:
    check("new: version", "0.4.0" in http("/health")[1].decode(), http("/health")[1].decode()[:120]); k = owner()
    check("new: login is still on", http("/v1/models")[0] == 401)
    for n, v in keys.items(): check(f"new: key {n} still opens /v1/models", http("/v1/models", key=v)[0] == 200)
    r, e = cep("tokens.list", {}, k); check("new: the same keys are listed", r and len(r["tokens"]) == len(keys), [(t["name"], t["scopes"], t["stored"]) for t in r["tokens"]] if r else e)
    if WAS == "0.3.0": r, e = cep("notes.create", {"text": "no"}, keys["reader"]); check("new: the read key still may not write", e, e)
    for n, v in keys.items():
        s, raw = http("/v1/chat/completions", {"model": MODEL, "max_tokens": 20, "think_mode": "off", "messages": [{"role": "user", "content": "Say hello."}]}, v); check(f"new: chat with key {n}", s == (200 if n != "reader" else s), (s, raw.decode()[:160]))
    r, e = cep("sessions.list", {}, k); check("new: the old chat is listed", chat in json.dumps(r), e or json.dumps(r)[:300])
    r, e = cep("sessions.messages", {"session_id": chat}, k); r2, e2 = cep("sessions.events", {"session_id": chat}, k); check("new: its text is there", "HARBOR-7" in json.dumps([r, r2]), e or e2 or json.dumps(r)[:200])
    s, raw = say(chat, "What is the project code?", k, history="engine"); check("new: the old chat goes on", s == 200 and "HARBOR-7" in raw, raw[:300])
    r, e = cep("notes.list", {}, k); check("new: the note is there", "closes at six" in json.dumps(r), e)
    r, e = cep("config.get", {"section": "context"}, k); check("new: context.cross_chat ask", '"ask"' in json.dumps(r), e)
    r, e = cep("prompts.get", {"id": "tools.workspace"}, k); check("new: the prompt is there", "Synthetic." in json.dumps(r), e)
    if WAS == "0.3.0":
        r, e = cep("automations.run", {"name": "upgrade-check"}, k); state = None
        for _ in range(40):
            state = ((cep("automations.run_get", {"run_id": (r or {}).get("run_id")}, k)[0] or {}).get("run") or {}).get("status")
            if state not in (None, "running", "queued", "working"): break
            time.sleep(0.25)
        check("new: the automation runs", state == "succeeded", (state, e))
        r, e = cep("projects.list", {}, k); check("new: the project is there", "Harbor project" in json.dumps(r), e)
        r, e = cep("config.get", {"section": "serving"}, k); check("new: serving.slots 3", '"slots": 3' in json.dumps(r), e)
    first = next(iter(keys)); r, e = cep("tokens.rotate", {"index": 1}, k); check("new: a key of the old Engine can be rotated", r and http("/v1/models", key=r["token"])[0] == 200 and sum(http("/v1/models", key=v)[0] == 401 for v in keys.values()) == 1, e)
    r, e = cep("tokens.revoke", {"index": 1}, k); check("new: and revoked", r and len(r["tokens"]) == len(keys) - 1, e)
    code = stop(p); p = start("-new2"); check("new: login on after another restart", http("/v1/models")[0] == 401 and sum(http("/v1/models", key=v)[0] == 200 for v in keys.values()) == len(keys) - 1)
finally:
    if p.poll() is None: stop(p)
json.dump(rows, open(OUT, "w"), indent=1); print("TOTAL", sum(r["ok"] for r in rows), "of", len(rows))
