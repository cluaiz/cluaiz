"""Run 114: API key security of branch feat/key-security on a Linux VM (isolated home, port 8011, server bound
to 0.0.0.0 for this run only so a request to the VM's own network address is not loopback).
Phase 1 (auth off): plain/hash storage, tokens.show, tokens.rotate, request windows with X-RateLimit-* headers
and 429 + Retry-After, loopback key from loopback and from the network address, scopes/groups, access log and
alerts, no key text in any log. Phase 2 (auth on, after `cluaiz token create`): no key 401, expiry, rotate,
wrong-key burst block, owner session not blocked.
Prints only true/false or codes, never a key. Usage: python3 keysec.py <home> <phase 1|2> <network ip>"""
import datetime
import json
import os
import sys
import time
import urllib.error
import urllib.request

HOME, PHASE, NETIP = sys.argv[1], sys.argv[2], sys.argv[3]
SESSION = open(os.path.join(HOME, "session.token")).read().strip()
FAILS = []
KEYS = []


def check(name, ok, detail=""):
    if not ok:
        FAILS.append(name)
    print(("PASS " if ok else "FAIL ") + name + (f"  [{str(detail)[:300]}]" if detail != "" else ""), flush=True)


def req(path, body=None, token=None, host="127.0.0.1"):
    h = {"Content-Type": "application/json"}
    if token:
        h["Authorization"] = "Bearer " + token
    r = urllib.request.Request(f"http://{host}:8011{path}", data=json.dumps(body).encode() if body is not None else None,
                               headers=h, method="POST" if body is not None else "GET")
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            return resp.status, {k.lower(): v for k, v in resp.headers.items()}, json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            b = json.loads(raw or b"null")
        except Exception:
            b = raw[:200].decode(errors="replace")
        return e.code, {k.lower(): v for k, v in e.headers.items()}, b


def code(b):
    if isinstance(b, dict):
        return b.get("code") or (b.get("error") or {}).get("code") if isinstance(b.get("error"), dict) else b.get("code") or b.get("error")
    return b


def cep(method, params=None, token=SESSION):
    s, h, b = req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)
    return (b or {}).get("result"), (b or {}).get("error")


def new_key(params):
    r, e = cep("tokens.create", params)
    if e:
        raise RuntimeError(json.dumps(e))
    KEYS.append(r["token"])
    return r


if PHASE == "1":
    r, e = cep("config.set", {"section": "auth", "patch": {"max_api_keys": 30}})
    check("auth.max_api_keys raised to 30 for this test", e is None, e)
    r = new_key({"name": "plainkey"})
    plain = r["token"]
    check("create with default storage -> stored plain", [t["stored"] for t in r["tokens"] if t["name"] == "plainkey"] == ["plain"], r["tokens"])
    check("tokens.list never holds a key", plain not in json.dumps(cep("tokens.list")[0]))
    r, e = cep("tokens.show", {"token": "plainkey"})
    check("tokens.show plain -> the same key", r and r["token"] == plain)
    r, e = cep("config.set", {"section": "auth", "patch": {"key_storage": "hash"}})
    check("switch key_storage to hash", e is None, e)
    perm = open(os.path.join(HOME, "config", "permission.json")).read()
    check("plain key no longer in permission.json", plain not in perm)
    r, e = cep("tokens.show", {"token": "plainkey"})
    check("tokens.show hashed -> key_hashed", e and e.get("data", {}).get("type") == "key_hashed", e)
    check("converted (hashed) key still works", req("/v1/models", token=plain)[0] == 200)
    r = new_key({"name": "hkey"})
    check("new key after switch -> stored hash", [t["stored"] for t in r["tokens"] if t["name"] == "hkey"] == ["hash"])
    check("hash key not in permission.json", r["token"] not in open(os.path.join(HOME, "config", "permission.json")).read())
    r2, e = cep("tokens.rotate", {"token": "hkey"})
    KEYS.append((r2 or {}).get("token", ""))
    check("rotate: new key works and differs (auth off: the old key is checked in phase 2)",
          r2 and req("/v1/models", token=r2["token"])[0] == 200 and r2["token"] != r["token"], e)
    old_hkey = r["token"]
    s_old, _, b_old = req("/v1/models", token=old_hkey)
    print("INFO auth off: the rotated-out key gets", s_old, json.dumps(b_old)[:120])
    # request windows
    ci = new_key({"name": "ci", "rate_limits": [{"max_requests": 3, "window_seconds": 60}]})["token"]
    seen = []
    for i in range(5):
        s, h, b = req("/v1/models", token=ci)
        seen.append((s, h.get("x-ratelimit-limit"), h.get("x-ratelimit-remaining"), h.get("x-ratelimit-reset"), h.get("retry-after"), code(b) if s != 200 else None))
    print("INFO ci 5 requests (status, limit, remaining, reset, retry-after, code):", seen)
    check("limit 3/60s: 3 x 200 with X-RateLimit-Remaining 2,1,0", [x[0] for x in seen[:3]] == [200] * 3 and [x[2] for x in seen[:3]] == ["2", "1", "0"], seen[:3])
    check("4th and 5th: 429 rate_limited with Retry-After and X-RateLimit-* headers",
          all(x[0] == 429 and x[4] and x[1] == "3" and x[3] for x in seen[3:]) and seen[3][5] == "rate_limited", seen[3:])
    # same limit through CEP
    s, h, b = req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "users.me", "params": {}}, ci)
    check("CEP call over the limit also 429", s == 429, (s, code(b)))
    two = new_key({"name": "two", "rate_limits": [{"max_requests": 100, "window_seconds": 60}, {"max_requests": 2, "window_seconds": 86400}]})["token"]
    seq = [req("/v1/models", token=two)[0] for _ in range(3)]
    check("two windows: the tighter (2/day) wins", seq == [200, 200, 429], seq)
    lst = cep("tokens.list")[0]
    row = [t for t in lst["tokens"] if t["name"] == "ci"][0]
    check("tokens.list shows remaining 0 and reset_at", "0" in json.dumps(row.get("limits")) and "reset_at" in json.dumps(row.get("limits")), row.get("limits"))
    # global limit on keys without their own
    cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": True, "limits": [{"max_requests": 2, "window_seconds": 60}]}}})
    g = new_key({"name": "glob"})["token"]
    seq = [req("/v1/models", token=g)[0] for _ in range(3)]
    check("auth.rate_limit.enabled: global 2/60s applies to a key without its own", seq == [200, 200, 429], seq)
    s_seq = [req("/v1/models", token=SESSION)[0] for _ in range(4)]
    check("owner session token is not rate limited", s_seq == [200] * 4, s_seq)
    cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": False}}})
    # sources
    lk = new_key({"name": "local", "sources": "loopback"})["token"]
    check("loopback key from 127.0.0.1 -> 200", req("/v1/models", token=lk)[0] == 200)
    s, h, b = req("/v1/models", token=lk, host=NETIP)
    check(f"loopback key from the network address {NETIP} -> refused", s in (401, 403), (s, code(b)))
    ak = new_key({"name": "anysrc"})["token"]
    s2 = req("/v1/models", token=ak, host=NETIP)[0]
    check("normal key from the network address -> 200", s2 == 200, s2)
    # scopes and groups
    rd = new_key({"name": "reader", "scopes": ["read"], "groups": ["models"]})["token"]
    r, e = cep("models.list", token=rd)
    check("reader: models.list allowed", e is None, e)
    r, e = cep("config.get", token=rd)
    check("reader: config.get refused forbidden", e and e.get("data", {}).get("type") == "forbidden", e)
    r, e = cep("tokens.create", {"name": "x"}, token=rd)
    check("reader: tokens.create refused", e is not None, e)
    # expiry at create
    r, e = cep("tokens.create", {"name": "old", "expires_at": "2020-01-01"})
    check("expires_at in the past refused invalid_params", e and e.get("data", {}).get("type") == "invalid_params", e)
    r = new_key({"name": "week", "expires_in_days": 7})
    req("/v1/models", token=r["token"])
    row = [t for t in cep("tokens.list")[0]["tokens"] if t["name"] == "week"][0]
    check("expires_in_days 7 -> expires_at set", bool(row.get("expires_at")), row.get("expires_at"))
    for i in range(3):
        req("/v1/models", token="sk-cluaiz-wrong%025d" % i)
    time.sleep(1)
    acc = cep("security.access", {})[0]
    results = sorted({x.get("result") for x in acc["lines"]})
    print("INFO access log results:", results, "lines", len(acc["lines"]))
    check("access log has bad_key, rate_limited, source_denied, scope_denied", {"bad_key", "rate_limited", "source_denied", "scope_denied"} <= set(results), results)
    check("security.access filter result=bad_key", all(x["result"] == "bad_key" for x in cep("security.access", {"result": "bad_key"})[0]["lines"]))
    summ = cep("security.summary")[0]
    print("INFO summary ips:", list((summ or {}).get("ips", {}).keys()))
    al = cep("security.alerts")[0]["alerts"]
    kinds = sorted({a["kind"] for a in al})
    check("alerts include rate_limited, new_ip, expires_soon", {"rate_limited", "new_ip", "expires_soon"} <= set(kinds), kinds)
    mk = cep("security.alerts_read", {})
    check("security.alerts_read marks them", mk[1] is None, mk)
    ev = cep("system.events", {"after": 0, "limit": 1000})[0]
    check("security.alert events in system.events", sum(1 for x in ev["events"] if x["name"] == "security.alert") > 0)
else:
    s, h, b = req("/v1/models")
    check("auth on: no key -> 401", s == 401, (s, code(b)))
    soon = new_key({"name": "soon", "expires_at": (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=4)).isoformat()})["token"]
    a = req("/v1/models", token=soon)[0]
    time.sleep(6)
    s, h, b = req("/v1/models", token=soon)
    check("expiry: 200 before, 401 token_expired after", a == 200 and s == 401 and code(b) == "token_expired", (a, s, code(b)))
    r, e = cep("tokens.rotate", {"token": "soon", "expires_in_days": 30})
    KEYS.append((r or {}).get("token", ""))
    check("rotate an expired key -> new key works, old key 401", r and req("/v1/models", token=r["token"])[0] == 200 and req("/v1/models", token=soon)[0] == 401, e)
    s, h, b = req("/v1/models", token="sk-cluaiz-neverissued00000000000000")
    check("auth on: an unknown key -> 401", s == 401, (s, code(b)))
    cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": True, "limits": [{"max_requests": 100, "window_seconds": 60}], "failed_auth_per_minute": 5}}})
    good = new_key({"name": "good"})["token"]
    codes = [req("/v1/models", token="sk-cluaiz-bad%026d" % i)[0] for i in range(14)]
    s, h, b = req("/v1/models", token="sk-cluaiz-bad")
    check("wrong keys: 401 then 429 too_many_failed_auth with Retry-After", codes[:5] == [401] * 5 and 429 in codes and s == 429 and code(b) == "too_many_failed_auth" and h.get("retry-after"), (codes, s, code(b), h.get("retry-after")))
    check("during the block a valid API key from that address is refused", req("/v1/models", token=good)[0] == 429)
    check("during the block the owner session token passes", req("/v1/models", token=SESSION)[0] == 200)
    al = sorted({a["kind"] for a in cep("security.alerts", {"unread_only": True})[0]["alerts"]})
    check("bad_key_burst alert", "bad_key_burst" in al, al)
    cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": False}}})
logs = ""
for f in os.listdir(HOME):
    if f.endswith((".jsonl", ".log", ".json")):
        logs += open(os.path.join(HOME, f), errors="replace").read()
logs += open(os.path.join(HOME, "config", "api_key_usage.json"), errors="replace").read() if os.path.exists(os.path.join(HOME, "config", "api_key_usage.json")) else ""
check("no key text in access log, alerts, usage or server log", not any(k and k in logs for k in KEYS), len(KEYS))
print(f"RESULT {len(FAILS)} failed: {FAILS}")
