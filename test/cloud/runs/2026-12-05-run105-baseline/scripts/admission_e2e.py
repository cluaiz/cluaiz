"""Run 105: the chat admission queue through a running Engine (port 8011, isolated home, a small chat
model). Checks: a full queue answers HTTP 429 `busy` with Retry-After at once; a turn that waits past
`serving.queue_timeout_seconds` gets `busy`; another organisation's single request starts right after
the running turn, ahead of the first organisation's queue; `auth.max_api_keys` limits tokens.create.
Usage: python admission_e2e.py <model id>"""
import json
import sys
import threading
import time
import urllib.error
import urllib.request

sys.path.insert(0, __file__.rsplit("/", 1)[0] + "/../../2026-12-05-run104-embeddings-vm/scripts")
from engine import Engine, check, summary  # noqa: E402

MODEL = sys.argv[1]
PORT = 8011


def chat(token, session, text, max_tokens=96):
    body = {"model": MODEL, "max_tokens": max_tokens, "temperature": 0, "session_id": session, "messages": [{"role": "user", "content": text}]}
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), headers)
    t0 = time.time()
    try:
        r = urllib.request.urlopen(req, timeout=900)
        r.read()
        return {"status": 200, "start": t0, "end": time.time()}
    except urllib.error.HTTPError as e:
        return {"status": e.code, "retry_after": e.headers.get("Retry-After"), "body": e.read().decode()[:200], "start": t0, "end": time.time()}


e = Engine("admission")
import os, shutil  # noqa: E401,E402
src = os.path.join(os.path.dirname(e.home), "models")
shutil.copytree(os.path.join(src, "models"), os.path.join(e.home, "models"))
reg = open(os.path.join(src, "config", "model_registry.json"), encoding="utf-8").read().replace(src, e.home)
open(os.path.join(e.home, "config", "model_registry.json"), "w", encoding="utf-8").write(reg)
json.dump({"serving": {"max_queued": 3, "per_org_max_queued": 0, "queue_timeout_seconds": 600}, "embeddings": {"enabled": False}}, open(os.path.join(e.home, "config", "settings.json"), "w"))
e.start()
try:
    s = e.call("sessions.create", {"title": "a"})["id"]
    chat(None, s, "hi", 8)  # load the model
    # 1. Full queue: 1 running + 3 waiting; the 5th and 6th are busy at once
    results = []
    threads = [threading.Thread(target=lambda: results.append(chat(None, s, "Count from 1 to 100 in words.", 300))) for _ in range(6)]
    for t in threads:
        t.start()
        time.sleep(0.02)
    for t in threads:
        t.join()
    busy = [r for r in results if r["status"] == 429]
    check("full queue: 4 answered, 2 busy", sorted(r["status"] for r in results) == [200] * 4 + [429] * 2, [r["status"] for r in results])
    check("busy comes at once with Retry-After and code busy", all(r["end"] - r["start"] < 2 and r["retry_after"] and '"busy"' in r["body"] for r in busy), [(round(r["end"] - r["start"], 2), r.get("retry_after")) for r in busy])

    # 2. Queue timeout
    e.call("config.set", {"section": "serving", "patch": {"queue_timeout_seconds": 2, "max_queued": 10}})
    results = []
    long = threading.Thread(target=lambda: results.append(chat(None, s, "Count from 1 to 200 in words.", 400)))
    long.start()
    time.sleep(0.5)
    waited = chat(None, s, "hi", 8)
    long.join()
    check("a turn that waits past queue_timeout_seconds is busy", waited["status"] == 429 and 1.5 < waited["end"] - waited["start"] < 6, {"status": waited["status"], "waited_s": round(waited["end"] - waited["start"], 2)})

    # 3. Fairness: alice (her own organisation) queues 4 turns, then bob 1: bob goes next
    e.call("config.set", {"section": "serving", "patch": {"queue_timeout_seconds": 600}})
    alice = e.call("tokens.create", {"name": "alice"})["token"]
    bob = e.call("tokens.create", {"name": "bob"})["token"]
    sa = e.call("sessions.create", {"title": "alice"}, token=alice)["id"]
    sb = e.call("sessions.create", {"title": "bob"}, token=bob)["id"]
    done = []
    lock = threading.Lock()

    def run(who, token, session):
        r = chat(token, session, "Count from 1 to 100 in words.", 300)
        with lock:
            done.append((who, r["status"], r["end"]))

    threads = [threading.Thread(target=run, args=(f"a{i}", alice, sa)) for i in range(5)]
    for t in threads:
        t.start()
        time.sleep(0.02)
    time.sleep(0.3)
    tb = threading.Thread(target=run, args=("b", bob, sb))
    tb.start()
    for t in threads + [tb]:
        t.join()
    order = [w for w, _, _ in sorted(done, key=lambda x: x[2])]
    check("another organisation's request goes right after the running turn", order.index("b") <= 1 and all(st == 200 for _, st, _ in done), order)

    # 4. auth.max_api_keys
    e.call("config.set", {"section": "auth", "patch": {"max_api_keys": 3}})
    e.call("tokens.create", {"name": "carol"})
    over = e.call("tokens.create", {"name": "dave"}, raw=True)
    check("auth.max_api_keys: the 4th key is refused at 3", "token_limit" in json.dumps(over), json.dumps(over)[:160])
finally:
    e.stop()
summary()
