# Live test of API key security on an isolated home and port 8011. Never prints a key.
import json, os, sys, urllib.request, urllib.error
home = sys.argv[1]
BASE = "http://127.0.0.1:8011"
session = open(os.path.join(home, "session.token")).read().strip()
def req(path, body=None, token=None, origin=None):
    h = {"Content-Type": "application/json"}
    if token: h["Authorization"] = "Bearer " + token
    if origin: h["Origin"] = origin
    r = urllib.request.Request(BASE + path, data=json.dumps(body).encode() if body is not None else None, headers=h, method="POST" if body is not None else "GET")
    try:
        with urllib.request.urlopen(r) as resp: return resp.status, dict(resp.headers), json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), json.loads(e.read() or b"null")
def cep(method, params=None, token=session):
    s, h, b = req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)
    return b.get("result"), b.get("error")
def show(label, v): print(f"{label}: {v}")
# 1 plain create, show works
r, e = cep("tokens.create", {"name": "plainkey"}); plain = r["token"]
show("create plain: stored", r["tokens"][0]["stored"]); show("list has key text", plain in json.dumps(cep("tokens.list")[0]))
r, e = cep("tokens.show", {"token": "plainkey"}); show("show plain returns same key", r["token"] == plain)
# 2 switch to hash
r, e = cep("config.set", {"section": "auth", "patch": {"key_storage": "hash"}}); show("switch note", r.get("note","")[:60])
perm = open(os.path.join(home, "config", "permission.json")).read(); show("plain key in permission.json after switch", plain in perm)
r, e = cep("tokens.show", {"token": "plainkey"}); show("show hashed error", e and e["data"].get("type"))
s, h, b = req("/v1/models", token=plain); show("converted key still works (HTTP)", s)
# 3 hashed create, rotate
r, e = cep("tokens.create", {"name": "ci", "expires_in_days": 7, "rate_limits": [{"max_requests": 2, "window_seconds": 60}]}); ci = r["token"]
show("ci stored", [t["stored"] for t in r["tokens"] if t["name"]=="ci"])
for i in range(3):
    s, h, b = req("/v1/models", token=ci)
    show(f"ci request {i+1}", (s, h.get("X-RateLimit-Remaining") or h.get("x-ratelimit-remaining"), h.get("Retry-After") or h.get("retry-after"), (b or {}).get("code") if isinstance(b, dict) else None))
lst = cep("tokens.list")[0]; ci_row = [t for t in lst["tokens"] if t["name"]=="ci"][0]
show("list ci limits", ci_row["limits"]); show("list ci expires_at set", bool(ci_row["expires_at"]))
r, e = cep("tokens.rotate", {"token": "ci"}); new = r["token"]
show("old ci after rotate", req("/v1/models", token=ci)[0]); show("rotated differs", new != ci)
# 4 expired key: edit expiry via file is not allowed while running; create with past expires_at must fail
r, e = cep("tokens.create", {"name": "old", "expires_at": "2020-01-01"}); show("past expiry refused", e and e["data"].get("type"))
# 5 scopes / groups
r, e = cep("tokens.create", {"name": "reader", "scopes": ["read"], "groups": ["models"]}); reader = r["token"]
r, e = cep("models.list", token=reader); show("reader models.list ok", e is None)
r, e = cep("config.get", token=reader); show("reader config.get", e and e["data"])
# 6 sources loopback (from 127.0.0.1 is allowed)
r, e = cep("tokens.create", {"name": "local", "sources": "loopback"}); show("loopback key from 127.0.0.1", req("/v1/models", token=r["token"])[0])
# 7 bad key + app access
show("bad key", req("/v1/models", token="sk-cluaiz-wrong000000000000000000000")[0:3:2])
cep("config.set", {"section": "auth", "patch": {"app_access": False}})
show("app origin with session", req("/v1/models", token=session, origin="http://tauri.localhost")[0:3:2])
cep("config.set", {"section": "auth", "patch": {"app_access": True}})
# 8 access log / summary / alerts
show("access bad_key lines", len(cep("security.access", {"result": "bad_key"})[0]["lines"]))
show("access scope_denied lines", len(cep("security.access", {"result": "scope_denied"})[0]["lines"]))
show("summary ips", list(cep("security.summary")[0]["ips"].keys()))
al = cep("security.alerts")[0]["alerts"]; show("alert kinds", sorted({a["kind"] for a in al}))
show("marked", cep("security.alerts_read", {})[0])
ev = cep("system.events", {"after": 0, "limit": 500})[0]; show("security.alert events", sum(1 for x in ev["events"] if x["name"]=="security.alert"))
logtxt = open(os.path.join(home, "access.jsonl")).read(); show("any key text in access log", any(k in logtxt for k in [plain, ci, new, reader]))
