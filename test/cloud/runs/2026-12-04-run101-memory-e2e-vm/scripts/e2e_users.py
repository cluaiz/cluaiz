"""Run 101 test 4: API keys, users, organisations, sharing and organisation removal (isolated home, port 8011).
PHASE=setup: keys, orgs, shared sessions, orgs.delete; PHASE=after_restart: the removal job ran."""
import json, os, sys, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check  # noqa: E402
PHASE = os.environ.get("PHASE", "setup")
KEYS = os.path.join(HOME, "..", "run101_keys.json")  # outside the run folder, never copied

def as_key(key, method, params=None):
    body = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/cep", json.dumps(body).encode(), {"Content-Type": "application/json", "Authorization": "Bearer " + key})
    try:
        return json.loads(urllib.request.urlopen(req, timeout=60).read())
    except urllib.error.HTTPError as e:
        return {"http_error": e.code}

if PHASE == "setup":
    keys = []
    for i in range(5):
        r = cep("tokens.create", raw=True)
        if "error" in r:
            print("tokens.create", i, r["error"]["message"]); break
        keys.append(r["result"]["token"])
    print("keys made:", len(keys), "listed:", len(cep("tokens.list")["tokens"]))
    sixth = cep("tokens.create", raw=True)
    print("6th tokens.create:", json.dumps(sixth.get("error"))[:300])
    check("the 6th key is refused with token_limit", "error" in sixth and "5" in sixth["error"]["message"])
    json.dump(keys, open(KEYS, "w"))
    me = [as_key(k, "users.me") for k in keys[:2]]
    print("users.me as key 1 and 2:", [json.dumps(m.get("result", m))[:200] for m in me])
    ids = [m.get("result", {}).get("user", {}).get("id") for m in me]
    check("two keys are two different users", len(set(ids)) == 2 and None not in ids, ids)
    # organisation, members, sharing (owner calls; the directory decides access from the header)
    org = cep("orgs.create", {"name": "Team A", "org_id": "org_team_a"}); print("orgs.create", org)
    cep("orgs.add_member", {"org_id": "org_team_a", "user_id": "u_sita", "role": "member"})
    print("orgs.get", json.dumps(cep("orgs.get", {"org_id": "org_team_a"}))[:300])
    sw = cep("users.switch", {"org_id": "org_team_a"}); check("users.switch to the org", sw.get("working_org") == "org_team_a", sw)
    for share in ["owner", "members", "org"]:
        s = f"s_share_{share}"
        cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": f"shared {share}"}]})
        ch = {"session_id": s, "share": share}
        if share == "members": ch["members"] = ["u_sita"]
        print("set_header", json.dumps(cep("sessions.set_header", ch))[:200])
        h = json.load(open(os.path.join(HOME, "memory", "sessions", s, "session.json")))
        check(f"{s}: header names org, owner and share", h.get("org_id") == "org_team_a" and h.get("owner") == "u_owner" and h.get("share") == share, {k: h.get(k) for k in ("org_id", "owner", "share", "members")})
    cep("users.switch", {"org_id": None})
    # what another user sees: needs a caller that is not the owner
    for share in ["owner", "members", "org"]:
        r = as_key(keys[1], "sessions.events", {"session_id": f"s_share_{share}"})
        print(f"key 2 reads s_share_{share}:", json.dumps(r)[:200])
    cep("orgs.set", {"org_id": "org_team_a", "settings": {"delete_after_days": 0}})
    d = cep("orgs.delete", {"org_id": "org_team_a"}); print("orgs.delete", d)
    check("orgs.delete gives deleting_after", "deleting_after" in d, d)
else:
    sessions = os.listdir(os.path.join(HOME, "memory", "sessions"))
    check("after the removal job: org folder gone", not os.path.exists(os.path.join(HOME, "memory", "orgs", "org_team_a")))
    check("after the removal job: its sessions gone", not any(s.startswith("s_share_") for s in sessions), [s for s in sessions if s.startswith("s_share")])
    users = cep("users.list")["users"]; print("users.list", users)
    check("users kept (u_owner, u_sita)", {"u_owner", "u_sita"} <= {u["id"] for u in users})
    keys = json.load(open(KEYS))
    for k in keys:
        cep("tokens.revoke", {"token": k})
    print("keys left:", len(cep("tokens.list")["tokens"]))
print("FAILED", check.failed)
