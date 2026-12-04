"""Item 1: each API key is its own user u_token_<name>; the session token and requests without a key while
auth is off stay the owner; keys are managed by the owner only; sharing separates the users; the old
permission.json key format stops the Engine until the move script has run. Auth on/off, host and port are
whatever the test home sets; nothing in the Engine changes them."""
import json
import os
import subprocess
import sys
import urllib.request
from engine import Engine, BIN, PORT, check, summary

HERE = os.path.dirname(os.path.abspath(__file__))

def chat(e, sid, token):
    body = {"model": "none", "messages": [{"role": "user", "content": "hi"}], "session_id": sid}
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), headers)
    try:
        return 200, urllib.request.urlopen(req, timeout=120).read().decode()[:200]
    except urllib.error.HTTPError as err:
        return err.code, err.read().decode()[:200]

def err_type(reply):
    return (reply.get("error") or {}).get("data", {}).get("type") or (reply.get("error") or {}).get("message", "")[:80]

# 1. Old format: the Engine refuses to start; the move script fixes it
old = Engine("t1_old", permission={"api_auth": {"required": True, "tokens": ["sk-cluaiz-test0000aaaa1111", "sk-cluaiz-test0000bbbb2222"]}})
env = dict(os.environ, CLUAIZ_HOME=old.home, CLUAIZ_PORT=str(PORT), CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1")
p = subprocess.run([BIN, "serve"], env=env, capture_output=True, text=True, timeout=120)
check("old key format: the Engine stops with code 78 and names the move script", p.returncode == 78 and "migrate_api_token_names.py" in (p.stderr + p.stdout), f"code {p.returncode}")
dry = subprocess.run([sys.executable, os.path.join(HERE, "migrate_api_token_names.py"), "--home", old.home], capture_output=True, text=True)
print(dry.stdout)
before = json.load(open(os.path.join(old.home, "config", "permission.json")))
check("dry run writes nothing", isinstance(before["api_auth"]["tokens"][0], str))
app = subprocess.run([sys.executable, os.path.join(HERE, "migrate_api_token_names.py"), "--home", old.home, "--apply"], capture_output=True, text=True)
print(app.stdout)
after = json.load(open(os.path.join(old.home, "config", "permission.json")))
check("apply: key1, key2 with the same values; required unchanged",
      after["api_auth"] == {"required": True, "tokens": [{"name": "key1", "token": "sk-cluaiz-test0000aaaa1111"}, {"name": "key2", "token": "sk-cluaiz-test0000bbbb2222"}]}, after["api_auth"])
check("backup kept", os.path.exists(os.path.join(old.home, "config", "permission.json.before-token-names")))
again = subprocess.run([sys.executable, os.path.join(HERE, "migrate_api_token_names.py"), "--home", old.home], capture_output=True, text=True)
check("run again: nothing to do", "nothing to do" in again.stdout)
old.start()
try:
    me = old.call("users.me", token="sk-cluaiz-test0000aaaa1111")
    check("after the move, auth on: key1 is u_token_key1", me["user"]["id"] == "u_token_key1", me["user"]["id"])
    r = old.call("users.me", token="", raw=True)
    check("auth on (as the home set it): no key is refused", r.get("http_status") == 401, r.get("http_status"))
finally:
    old.stop()

# 2. Default home (auth off): named keys made by the owner
e = Engine("t1_users").start()
try:
    a = e.call("tokens.create", {"name": "alice"})
    b = e.call("tokens.create", {"name": "bob"})
    check("tokens.create with a name", a["name"] == "alice" and a["user"] == "u_token_alice" and a["token"].startswith("sk-cluaiz-"), {k: a[k] for k in ("name", "user")})
    check("tokens.create refuses a used name", "invalid_params" in json.dumps(e.call("tokens.create", {"name": "alice"}, raw=True)))
    A, B = a["token"], b["token"]
    check("auth stays off (not changed by tokens.create)", e.call("tokens.list")["api_auth_required"] is False)
    check("session token is u_owner", e.call("users.me")["user"]["id"] == "u_owner")
    check("no token (auth off) is u_owner", e.call("users.me", token="")["user"]["id"] == "u_owner")
    check("key alice is u_token_alice", e.call("users.me", token=A)["user"]["id"] == "u_token_alice")
    check("key bob is u_token_bob", e.call("users.me", token=B)["user"]["id"] == "u_token_bob")
    check("a key cannot create keys (owner only)", "forbidden" in json.dumps(e.call("tokens.create", {"name": "x"}, token=A, raw=True)).lower())
    check("a key cannot list keys", "forbidden" in json.dumps(e.call("tokens.list", token=A, raw=True)).lower())
    check("a key cannot list users (owner only)", "forbidden" in json.dumps(e.call("users.list", token=A, raw=True)).lower())

    s = e.call("sessions.create", {"title": "alice private", "share": "owner"}, token=A)
    check("alice's session names her as owner", s["owner"] == "u_token_alice", s["owner"])
    e.call("sessions.put_messages", {"session_id": s["id"], "messages": [{"id": "m1", "sender": "user", "text": "secret"}]}, token=A)
    check("alice reads her session", e.call("sessions.messages", {"session_id": s["id"]}, token=A)["total"] == 1)
    check("bob gets session_not_found for it", err_type(e.call("sessions.messages", {"session_id": s["id"]}, token=B, raw=True)) == "session_not_found")
    check("bob cannot write to it", err_type(e.call("sessions.put_messages", {"session_id": s["id"], "messages": [{"id": "m2", "sender": "user", "text": "x"}]}, token=B, raw=True)) == "session_not_found")
    status, body = chat(e, s["id"], B)
    check("bob's chat request into it: 404 session_not_found", status == 404 and "session_not_found" in body, status)
    check("bob does not see it in sessions.list", s["id"] not in json.dumps(e.call("sessions.list", {}, token=B)))
    status, body = chat(e, s["id"], A)
    check("alice's chat request passes the session check", "session_not_found" not in body, f"{status} {body[:80]}")

    org = e.call("orgs.create", {"name": "Team"}, token=A)
    e.call("orgs.add_member", {"org_id": org["id"], "user_id": "u_token_bob", "role": "member"}, token=A)
    shared = e.call("sessions.create", {"title": "team", "org_id": org["id"], "share": "org"}, token=A)
    e.call("sessions.put_messages", {"session_id": shared["id"], "messages": [{"id": "m1", "sender": "user", "text": "for the team"}]}, token=A)
    check("bob reads a session shared with the organisation", e.call("sessions.messages", {"session_id": shared["id"]}, token=B)["total"] == 1)
    owner_list = e.call("users.list")
    check("the owner sees both key users", {"u_token_alice", "u_token_bob"} <= {u["id"] for u in owner_list["users"]}, [u["id"] for u in owner_list["users"]])
    r = e.call("tokens.revoke", {"token": "bob"})
    check("tokens.revoke by name", r["revoked_token"] == B)
    check("a revoked key is the owner again only while auth is off (no user)", e.call("users.me", token=B)["user"]["id"] == "u_owner")
finally:
    e.stop()
summary()
