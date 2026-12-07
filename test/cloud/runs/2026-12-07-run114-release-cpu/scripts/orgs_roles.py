"""Run 114: users, organisations and roles on a running Engine (isolated home, port 8011, a chat model).
Run 93's e2e_orgs.py checks (updated: sessions are made with sessions.create, run 93 wrote to free ids) plus the
four roles with API keys as users: owner, admin, member, viewer and an outsider.
Usage: CLUAIZ_HOME=<home> python3 orgs_roles.py <chat model id>"""
import datetime
import json
import os
import sys
import urllib.error
import urllib.request

HOME = os.environ["CLUAIZ_HOME"]
MODEL = sys.argv[1]
OWNER = open(os.path.join(HOME, "session.token")).read().strip()
FAILS = []


def check(name, ok, detail=""):
    if not ok:
        FAILS.append(name)
    print(("PASS " if ok else "FAIL ") + name + (f"  [{str(detail)[:300]}]" if detail != "" else ""), flush=True)


def post(path, body, token=OWNER):
    r = urllib.request.Request("http://127.0.0.1:8011" + path, json.dumps(body).encode(),
                               {"Content-Type": "application/json", "Authorization": "Bearer " + token})
    try:
        return 200, json.loads(urllib.request.urlopen(r, timeout=300).read())
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"{}")


def raw(method, params=None, token=OWNER):
    return post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)[1]


def cep(method, params=None, token=OWNER):
    r = raw(method, params, token)
    if "error" in r:
        raise RuntimeError(f"{method}: {json.dumps(r['error'])[:400]}")
    return r["result"]


def chat(sid, token):
    return post("/v1/chat/completions", {"model": MODEL, "session_id": sid, "max_tokens": 8, "think_mode": "off",
                                         "messages": [{"role": "user", "content": "Say hi."}]}, token)


me = cep("users.me")
check("owner is u_owner with a personal org", me["user"]["id"] == "u_owner" and any(o["id"] == "org_u_owner" and o["personal"] for o in me["orgs"]), me)
s = cep("sessions.create", {"title": "Private"})["id"]
cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": "secret plan"}]})
h = cep("sessions.header", {"session_id": s})
check("new session owned by the caller in the personal org", h.get("owner") == "u_owner" and h.get("org_id") == "org_u_owner", h)

keys = {n: cep("tokens.create", {"name": n})["token"] for n in ("ana", "mem", "vic", "out")}
org = cep("orgs.create", {"name": "Acme Test"})
oid = org["id"]
check("org created", oid == "org_acme-test" and org["owner"] == "u_owner" and not org["personal"], org)
dup = raw("orgs.create", {"name": "Acme Test"})
check("same id refused org_exists", "error" in dup and dup["error"]["data"]["type"] == "org_exists", dup)
for user, role in (("u_token_ana", "admin"), ("u_token_mem", "member"), ("u_token_vic", "viewer")):
    cep("orgs.add_member", {"org_id": oid, "user_id": user, "role": role})
got = cep("orgs.get", {"org_id": oid})
check("three members with their roles", sorted((m["user"], m["role"]) for m in got["members"]) == [("u_token_ana", "admin"), ("u_token_mem", "member"), ("u_token_vic", "viewer")], got["members"])
cep("orgs.set", {"org_id": oid, "rules": "Answer in English."})
check("rules saved", cep("orgs.get", {"org_id": oid})["rules"] == "Answer in English.")
check("orgs.list has it", oid in json.dumps(cep("orgs.list")))
check("users.list has the members", {u["id"] for u in cep("users.list")["users"]} >= {"u_owner", "u_token_ana", "u_token_mem", "u_token_vic"})

h = cep("sessions.set_header", {"session_id": s, "org_id": oid, "share": "org"})
check("session moved to the org and shared with it", h["org_id"] == oid and h["share"] == "org", h)
bad = raw("sessions.set_header", {"session_id": s, "org_id": "org_nobody"})
check("moving to an org the caller is not in refused", "error" in bad, bad)

# roles
for name, role in (("ana", "admin"), ("mem", "member"), ("vic", "viewer")):
    r = raw("sessions.messages", {"session_id": s}, keys[name])
    check(f"{role}: reads the shared session", "secret plan" in json.dumps(r), json.dumps(r)[:200])
r = raw("sessions.messages", {"session_id": s}, keys["out"])
check("outsider: cannot read it", "secret plan" not in json.dumps(r) and "error" in r, json.dumps(r)[:200])
check("outsider: not in sessions.list", s not in json.dumps(raw("sessions.list", {}, keys["out"])))
r = raw("sessions.put_messages", {"session_id": s, "messages": [{"id": "mm", "sender": "user", "text": "member note"}]}, keys["mem"])
check("member: can write to the shared session", "error" not in r, r)
st, r = chat(s, keys["mem"])
check("member: can chat in it", st == 200, (st, json.dumps(r)[:200]))
r = raw("sessions.put_messages", {"session_id": s, "messages": [{"id": "vv", "sender": "user", "text": "viewer note"}]}, keys["vic"])
check("viewer: write refused -32002 needs write", r.get("error", {}).get("code") == -32002, r)
st, r = chat(s, keys["vic"])
check("viewer: chat refused 403 read_only", st == 403 and r.get("error", {}).get("code") == "read_only", (st, r))
r = raw("orgs.add_member", {"org_id": oid, "user_id": "u_token_out", "role": "member"}, keys["mem"])
check("member: cannot add members", "error" in r, r)
r = raw("orgs.add_member", {"org_id": oid, "user_id": "u_token_out", "role": "viewer"}, keys["ana"])
print("INFO admin adds a member:", json.dumps(r)[:300])
r2 = raw("sessions.messages", {"session_id": s}, keys["out"])
print("INFO after the admin's add, outsider reads:", "secret plan" in json.dumps(r2))
r = raw("orgs.delete", {"org_id": oid}, keys["ana"])
print("INFO admin deletes the org:", json.dumps(r)[:200])
r = raw("orgs.remove_member", {"org_id": oid, "user_id": "u_token_mem"})
check("owner removes a member", "error" not in r, r)
r = raw("sessions.messages", {"session_id": s}, keys["mem"])
check("removed member can no longer read", "secret plan" not in json.dumps(r), json.dumps(r)[:200])

# working org and its settings (a second org: the admin above marked the first for deletion, and an org being
# deleted is not a working org, as users.switch's page says)
sw0 = raw("users.switch", {"org_id": oid})
print("INFO users.switch to the org marked for deletion:", json.dumps(sw0)[:200])
oid = cep("orgs.create", {"name": "Beta Test"})["id"]
cep("orgs.set", {"org_id": oid, "settings": {"delete_after_days": 7, "default_share": "org"}})
sw = cep("users.switch", {"org_id": oid})
check("switched to the org", sw["working_org"] == oid and cep("users.me")["working_org"] == oid, sw)
s2 = cep("sessions.create", {"title": "team"})["id"]
h2 = cep("sessions.header", {"session_id": s2})
check("new session goes to the working org with its default share", h2.get("org_id") == oid and h2.get("share") == "org", h2)
check("switch to a foreign org refused", "error" in raw("users.switch", {"org_id": "org_nobody"}))
check("switch back to personal", cep("users.switch", {"org_id": None})["working_org"] == "org_u_owner")
cep("sessions.delete", {"session_id": s2})
d = cep("orgs.delete", {"org_id": oid})
hours = (datetime.datetime.fromisoformat(d["deleting_after"].replace("Z", "+00:00")) - datetime.datetime.now(datetime.timezone.utc)).total_seconds() / 3600
check("deletion date follows the org's own setting (7 days)", 167 <= hours <= 168, hours)
check("the first org's session still there", "secret plan" in json.dumps(cep("sessions.messages", {"session_id": s})))
check("personal org cannot be deleted", "error" in raw("orgs.delete", {"org_id": "org_u_owner"}))
print(f"RESULT {len(FAILS)} failed: {FAILS}")
sys.exit(len(FAILS))
