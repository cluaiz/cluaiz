"""Small CEP client for the storage / projects end-to-end test (isolated home, port 8011)."""
import json
import os
import time
import urllib.request

PORT = int(os.environ.get("CEP_PORT", "8011"))
HOME = os.environ["CLUAIZ_HOME"]
_ID = [0]


def token():
    path = os.path.join(HOME, "session.token")
    return open(path).read().strip() if os.path.exists(path) else ""


def cep(method, params=None, raw=False):
    _ID[0] += 1
    body = {"jsonrpc": "2.0", "id": _ID[0], "method": method, "params": params or {}}
    headers = {"Content-Type": "application/json"}
    if token():
        headers["Authorization"] = "Bearer " + token()
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/cep", json.dumps(body).encode(), headers)
    reply = json.loads(urllib.request.urlopen(req, timeout=600).read())
    if raw:
        return reply
    if "error" in reply:
        raise RuntimeError(f"{method}: {json.dumps(reply['error'])[:600]}")
    return reply["result"]


def task(method, params=None):
    started = cep(method, params)
    tid = started["task"]["task_id"]
    while True:
        time.sleep(0.3)
        t = cep("tasks.get", {"task_id": tid})
        t = t.get("task", t)
        if t.get("status") not in ("working", "input_required", None):
            r = cep("tasks.result", {"task_id": tid}, raw=True)
            t["result"] = r.get("result")
            t["error"] = r.get("error")
            return t


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""), flush=True)
    if not ok:
        check.failed += 1


check.failed = 0
