#!/usr/bin/env python3
"""A whole Engine on an isolated home and port 8011: chat, tools, embeddings, speech, an automation, API keys, the
login switch and a restart. live.py <cluaiz> <home> <out.json> [gpu]. No key is written to the output."""
import base64, json, os, subprocess, sys, time, urllib.error, urllib.request
BIN, HOME, OUT, GPU = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3], "gpu" in sys.argv[4:]
BASE, rows = "http://127.0.0.1:8011", []

def check(name, ok, detail=""):
    rows.append({"check": name, "ok": bool(ok), "detail": str(detail)[:400]}); print("PASS" if ok else "FAIL", name, "|", str(detail)[:200], flush=True)

def http(path, body=None, key=None, timeout=300):
    head = {"Content-Type": "application/json"}
    if key: head["Authorization"] = "Bearer " + key
    ask = urllib.request.Request(BASE + path, None if body is None else json.dumps(body).encode(), head)
    try:
        with urllib.request.urlopen(ask, timeout=timeout) as r: return r.status, r.read()
    except urllib.error.HTTPError as e: return e.code, e.read()

def cep(method, params=None, key=None):
    status, raw = http("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, key)
    try: d = json.loads(raw)
    except ValueError: return None, {"http": status}
    if status == 401: return None, {"http": 401}
    return d.get("result"), d.get("error")

def start(n):
    log = open(OUT.replace(".json", f"-server{n}.log"), "w", encoding="utf-8")
    env = {**(os.environ if os.name == "nt" else {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": os.environ["HOME"]}), "CLUAIZ_HOME": HOME, "CLUAIZ_PORT": "8011", "CLUAIZ_NONINTERACTIVE": "1", "NO_COLOR": "1"}
    p = subprocess.Popen([BIN, "-v", "serve"], stdout=log, stderr=subprocess.STDOUT, env=env)
    for _ in range(240):
        if p.poll() is not None: raise SystemExit(f"server ended with {p.returncode}")
        try:
            if http("/health", timeout=2)[0] == 200: return p
        except OSError: pass
        time.sleep(0.5)
    raise SystemExit("no /health")

def stop(p):
    p.terminate()
    return p.wait(60)

def vram():
    try: return int(subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"]).split()[0])
    except (OSError, ValueError, subprocess.CalledProcessError): return -1

p = start(1)
try:
    owner = open(os.path.join(HOME, "session.token")).read().strip()
    check("health", True, http("/health")[1].decode()[:200])
    before = vram(); models = cep("models.list")[0]; models = models if isinstance(models, list) else models["models"]
    kind = lambda c: [m["id"] for m in models if m["category"] == c]
    check("models.list", kind("chat"), [m["id"] for m in models])
    chat = sorted(kind("chat"), key=lambda m: ("2b" not in m, m))[0]
    ask = lambda text, **more: http("/v1/chat/completions", {"model": chat, "temperature": 0, "max_tokens": 200, "think_mode": "off", "messages": [{"role": "user", "content": text}], **more})
    t = time.time(); s, raw = ask("What is the capital of France? One word."); d = json.loads(raw)
    check("chat", s == 200 and "paris" in d["choices"][0]["message"]["content"].lower(), (s, chat, d.get("choices", d), round(time.time() - t, 1)))
    if GPU: check("chat model is on the GPU", vram() - before > 500, f"{before} -> {vram()} MiB")
    s, raw = ask("Count from 1 to 10.", stream=True); lines = [l for l in raw.decode().splitlines() if l.startswith("data:")]
    said = "".join((json.loads(l[5:]).get("choices") or [{}])[0].get("delta", {}).get("content") or "" for l in lines if "[DONE]" not in l)
    check("chat, streamed", s == 200 and "10" in said and "[DONE]" in lines[-1], (len(lines), said))
    s, raw = ask("What is 17 + 25? Think first.", think_mode="on", max_tokens=1500); d = json.loads(raw)
    check("chat with thinking", s == 200 and "42" in d["choices"][0]["message"]["content"], (s, d["choices"][0]["message"].get("content"), d["choices"][0]["finish_reason"]) if s == 200 else d)
    tool = [{"type": "function", "function": {"name": "get_weather", "description": "Weather of a city", "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]
    s, raw = ask("What is the weather in Oslo? Call get_weather.", tools=tool); d = json.loads(raw)
    calls = d["choices"][0]["message"].get("tool_calls") if s == 200 else None
    check("tool call", calls and calls[0]["function"]["name"] == "get_weather" and "oslo" in calls[0]["function"]["arguments"].lower(), calls or d)
    if kind("embedding"):
        s, raw = http("/v1/embeddings", {"model": kind("embedding")[0], "input": ["a cat", "a kitten", "a tax form"]}); d = json.loads(raw)
        v = [x["embedding"] for x in d["data"]] if s == 200 else []
        dot = lambda a, b: sum(x * y for x, y in zip(a, b))
        check("embeddings", v and dot(v[0], v[1]) > dot(v[0], v[2]), (kind("embedding")[0], [len(x) for x in v], [round(dot(v[0], v[i]), 3) for i in (1, 2)] if v else d))
    wav = None
    if kind("tts"):
        s, raw = http("/v1/audio/speech", {"model": kind("tts")[0], "input": "The meeting starts at nine in the morning.", "voice": "af_heart"}, timeout=600)
        try: wav = json.loads(raw)["output"]["audio_data"]; sound = base64.b64decode(wav.split(",")[1])
        except (ValueError, KeyError, TypeError): sound = b""
        check("speech", s == 200 and sound[:4] == b"RIFF" and len(sound) > 50000, (s, kind("tts")[0], len(sound)))
    if wav and kind("stt"):
        s, raw = http("/v1/audio/transcriptions", {"model": kind("stt")[0], "input_source": {"type": "base64", "data": wav}, "language": "en"}, timeout=600)
        check("speech to text of that speech", s == 200 and "meeting" in raw.decode().lower(), (s, kind("stt")[0], raw.decode()[:250]))
    r, e = cep("sessions.create", {"title": "Release check"}); sid = r["session_id"] if r and "session_id" in r else (r or {}).get("id")
    s, raw = ask("The project code is HARBOR-7. Reply OK.", session_id=sid); s2, raw2 = ask("What is the project code?", session_id=sid, history="engine")
    check("a chat kept by the Engine", s == s2 == 200 and "HARBOR-7" in raw2.decode(), json.loads(raw2).get("choices", raw2[:200]))
    text = "automation: cluaiz.automation/1\nname: release-check\nsteps:\n  - set: { greeting: hi }\n"
    r, e = cep("automations.save", {"text": text, "format": "yaml", "overwrite": True}); check("automations.save", e is None, e or r["automation"]["name"])
    r, e = cep("automations.run", {"name": "release-check"}); run = (r or {}).get("run_id"); state = None
    for _ in range(40):
        state = ((cep("automations.run_get", {"run_id": run})[0] or {}).get("run") or {}).get("status")
        if state not in (None, "running", "queued", "working"): break
        time.sleep(0.25)
    check("automations.run", state == "succeeded", (state, e))
    r, e = cep("notes.create", {"text": "Release check note", "scope": "global"}); r, e2 = cep("notes.list"); check("notes", e is None and "Release check note" in json.dumps(r), e or e2)
    # Keys and the login switch
    keys = {}
    for name, more in (("reader", {"scopes": ["read"]}), ("writer", {"scopes": ["read", "write"]}), ("temp", {})):
        r, e = cep("tokens.create", {"name": name, **more}, owner); keys[name] = (r or {}).get("token"); check(f"tokens.create {name}", keys[name], e)
    r, e = cep("config.set", {"section": "engine", "patch": {"api_auth": {"required": True}}}, owner); check("login on", e is None, e)
    check("no key: refused", http("/v1/models")[0] == 401); check("wrong key: refused", http("/v1/models", key="sk-cluaiz-none")[0] == 401)
    for name in keys: check(f"key {name} opens /v1/models", http("/v1/models", key=keys[name])[0] == 200)
    check("reader may not write", (cep("notes.create", {"text": "x"}, keys["reader"])[1] or {}).get("data", {}).get("type"), cep("notes.create", {"text": "x"}, keys["reader"])[1])
    for section, patch in (("engine", {"api_auth": {"required": False}}), ("engine", {"agent_security_mode": "full_access"}), ("auth", {"app_access": False})):
        r, e = cep("config.set", {"section": section, "patch": patch}, keys["writer"]); check(f"a write key may not change {section} {list(patch)[0]}", e and e.get("data", {}).get("type") == "forbidden", e or "changed")
    r, e = cep("config.get", {}, owner); check("config.get has no key", r and not any(k and k in json.dumps(r) for k in keys.values()), e)
    r, e = cep("tokens.rotate", {"token": "temp"}, owner); fresh = (r or {}).get("token")
    check("rotated: the old key is refused, the new one works", http("/v1/models", key=keys["temp"])[0] == 401 and fresh and http("/v1/models", key=fresh)[0] == 200, e)
    r, e = cep("tokens.revoke", {"token": "temp"}, owner); check("revoked: refused", http("/v1/models", key=fresh)[0] == 401, e)
    code = stop(p); check("stop", os.name == "nt" or code in (0, -15), code)
    p = start(2); owner = open(os.path.join(HOME, "session.token")).read().strip()
    check("after a restart the login is still on", http("/v1/models")[0] == 401); check("after a restart a key still works", http("/v1/models", key=keys["writer"])[0] == 200); check("after a restart a revoked key stays refused", http("/v1/models", key=fresh)[0] == 401)
    r, e = cep("sessions.messages", {"session_id": sid}, owner); check("after a restart the chat is there", "HARBOR-7" in json.dumps(r), (r or {}).get("total", e))
    s, raw = http("/v1/chat/completions", {"model": chat, "max_tokens": 50, "think_mode": "off", "temperature": 0, "messages": [{"role": "user", "content": "What is the capital of Italy? One word."}]}, keys["writer"])
    check("a chat with a key after the restart", s == 200 and b"Rome" in raw, s)
    r, e = cep("config.set", {"section": "engine", "patch": {"api_auth": {"required": False}}}, owner); n = len(cep("tokens.list")[0]["tokens"])
    check("login off, the keys stay", http("/v1/models")[0] == 200 and n == 2, (e, n))
finally:
    if p.poll() is None: stop(p)
json.dump(rows, open(OUT, "w"), indent=1)
print("TOTAL", sum(r["ok"] for r in rows), "of", len(rows))
