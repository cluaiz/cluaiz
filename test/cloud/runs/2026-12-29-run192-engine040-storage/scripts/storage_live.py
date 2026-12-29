#!/usr/bin/env python3
"""storage_live.py <cluaiz> <home> <out.json>: what fills the disk, and a model that is deleted and put back, on a
running Engine with an isolated home and port 8011. On Linux the bin is the one of that home; on Windows it is the real
Recycle Bin of the user who runs it, and the thing is put back as the user would do it."""
import json, os, shutil, subprocess, sys, time
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "live.py")).read().split("\np = start(1)\n")[0]
if os.name != "nt": src = src.replace('"CLUAIZ_HOME": HOME,', '"CLUAIZ_HOME": HOME, **({"XDG_DATA_HOME": DATA} if BIN_THERE else {}),')
exec(src)
DATA, BIN_THERE = os.path.join(HOME, "data"), True
def models(): r = cep("models.list")[0]; return r if isinstance(r, list) else r["models"]
def usage(kind=None):
    for _ in range(240):
        r, e = cep("storage.usage", {"kind": kind} if kind else {})
        if e: return {"error": e}
        if not r["counting"]: return r
        time.sleep(0.25)
    return r
def size(top): return sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(top) for f in fs if not os.path.islink(os.path.join(d, f)))
def put_back(folder):
    name = os.path.basename(folder)
    if os.name != "nt":
        shutil.move(os.path.join(DATA, "Trash", "files", name), folder); os.remove(os.path.join(DATA, "Trash", "info", name + ".trashinfo")); return
    script = "$s=New-Object -ComObject Shell.Application; $i=$s.Namespace(10).Items() | ? { $_.Name -in '%s','%s' } | select -First 1; if(!$i){exit 3}; $from=$i.Path; Move-Item -LiteralPath $from -Destination '%s'" % (name, os.path.splitext(name)[0], folder)
    subprocess.run(["powershell", "-NoProfile", "-Command", script], check=True, timeout=120)
def answer(model):
    s, raw = http("/v1/chat/completions", {"model": model, "temperature": 0, "max_tokens": 40, "think_mode": "off", "messages": [{"role": "user", "content": "What is the capital of France? One word."}]})
    return s == 200 and "paris" in raw.decode().lower(), (s, raw.decode()[:200])
if os.name != "nt": os.makedirs(os.path.join(DATA, "Trash"), exist_ok=True)
p = start("-storage")
try:
    t = time.time(); first, e = cep("storage.usage"); check("storage.usage answers at once", e is None and time.time() - t < 1, (round(time.time() - t, 3), e))
    t = time.time(); u = usage(); kinds = {k["kind"]: k for k in u.get("kinds", [])}
    check("ten kinds, the sum is the whole", len(kinds) == 10 and sum(k["bytes"] for k in kinds.values()) == u["used_bytes"], (u.get("used_bytes"), round(time.time() - t, 1)))
    check("the disk", u["disk"] and u["disk"]["free_bytes"] < u["disk"]["total_bytes"], u["disk"])
    real = sum(size(m["local_dir"]) for m in models() if m.get("local_dir")) or None
    check("models as on the disk", real is None or kinds["models"]["bytes"] == real, (kinds["models"], real))
    chat = [m for m in models() if m["category"] == "chat"][0]; model = chat["id"]
    ok, said = answer(model); check("the model answers", ok, said)
    for mode in ("bin", None):
        r, e = cep("models.delete", {"model": model, **({"mode": mode} if mode else {})}); check(f"delete, mode {mode}", r and r["went"] == "bin", r or e)
        if not r: break
        folder = r["dir"] if os.path.isabs(r["dir"]) else os.path.join(HOME, r["dir"])
        check("its folder is gone, the list knows", not os.path.exists(folder) and model not in [m["id"] for m in models()], folder)
        less = usage(); left = {k["kind"]: k for k in less["kinds"]}["models"]["bytes"]
        check("the count is less", left < kinds["models"]["bytes"], (kinds["models"]["bytes"], left))
        put_back(folder); check("put back: listed again", model in [m["id"] for m in models()], [m["id"] for m in models()])
        ok, said = answer(model); check("put back: it answers without a restart", ok, said)
    r, e = cep("sessions.create", {"title": "Harbor"}); chat = r["id"]
    s, raw = http("/v1/chat/completions", {"model": model, "session_id": chat, "max_tokens": 20, "think_mode": "off", "messages": [{"role": "user", "content": "The harbor code is 4711. Say ok."}]})
    r, e = cep("sessions.delete", {"session_id": chat, "mode": "bin"}); check("a chat goes into the bin", r and r["went"] == "bin", r or e)
    if r and r["went"] == "bin":
        put_back(os.path.join(HOME, "memory", "sessions", chat))
        r, e = cep("sessions.export", {"session_id": chat}); check("put back: the chat has its messages", r and "4711" in json.dumps(r), e or "4711 found")
        r, e = cep("sessions.delete", {"session_id": chat, "mode": "permanent"}); check("the chat, permanently", r and r["went"] == "permanent", r or e)
finally:
    stop(p); json.dump(rows, open(OUT, "w"), indent=1); print(sum(r["ok"] for r in rows), "of", len(rows))
