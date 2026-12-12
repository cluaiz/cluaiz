import json, sys, pathlib, time, urllib.request
home = pathlib.Path(sys.argv[1]); S = next(home.rglob("session.token")).read_text().strip()
def cep(method, params=None):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}).encode()
    r = urllib.request.Request("http://127.0.0.1:8011/v1/cep", data=body, headers={"Content-Type": "application/json", "Authorization": "Bearer " + S})
    with urllib.request.urlopen(r) as resp: return json.loads(resp.read())
def task(method, params):
    t = cep(method, params)["result"]["task"]["task_id"]
    for _ in range(120):
        g = cep("tasks.get", {"task_id": t})["result"]
        if g.get("status") not in ("working", "submitted"): break
        time.sleep(0.5)
    return cep("tasks.result", {"task_id": t})
db = (home.parent / "copy-live.db").as_posix()
print("set_store:", "error" not in cep("storage.set_store", {"kind": "sql", "name": "local-db", "url": "sqlite:" + db}))
print("notes.create:", "error" not in cep("notes.create", {"text": "Live copy check fact", "scope": "global"}))
r = task("storage.copy", {"from": "files", "to": "local-db"})
print("storage.copy files -> local-db records:", json.dumps(r.get("result", r).get("records", r)))
