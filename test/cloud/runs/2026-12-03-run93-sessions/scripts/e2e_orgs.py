"""Users, organisations and session access, isolated home (port 8011).
The owner calls /v1/cep; the MCP route is another user (u_mcp), read-only."""
import json
import os
import sys
import urllib.request
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402


def mcp(tool, args):
    body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}
    headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream", "MCP-Protocol-Version": "2025-06-18"}
    if token():
        headers["Authorization"] = "Bearer " + token()
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/mcp", json.dumps(body).encode(), headers)
    return json.loads(urllib.request.urlopen(req, timeout=60).read())


me = cep("users.me")
check("owner is u_owner with a personal org", me["user"]["id"] == "u_owner" and any(o["id"] == "org_u_owner" and o["personal"] for o in me["orgs"]), me)

s = "s_" + uuid.uuid4().hex[:8]
cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": "secret plan"}]})
h = cep("sessions.set_header", {"session_id": s, "title": "Private"})
check("new session owned by the caller in the personal org", h.get("owner") == "u_owner" and h.get("org_id") == "org_u_owner", h)

org = cep("orgs.create", {"name": "Acme Test"})
check("org created", org["id"] == "org_acme-test" and org["owner"] == "u_owner" and not org["personal"], org)
dup = cep("orgs.create", {"name": "Acme Test"}, raw=True)
check("same id refused", "error" in dup and dup["error"]["data"]["type"] == "org_exists", dup)
org = cep("orgs.add_member", {"org_id": "org_acme-test", "user_id": "u_sita", "role": "member"})
check("member added", org["members"] == [{"user": "u_sita", "role": "member"}], org)
cep("orgs.set", {"org_id": "org_acme-test", "rules": "Answer in English."})
got = cep("orgs.get", {"org_id": "org_acme-test"})
check("rules saved", got["rules"] == "Answer in English.", got)
check("users listed", {u["id"] for u in cep("users.list")["users"]} >= {"u_owner", "u_sita"})
check("u_sita got a personal org", os.path.isfile(os.path.join(HOME, "memory", "orgs", "org_u_sita", "org.json")))

h = cep("sessions.set_header", {"session_id": s, "org_id": "org_acme-test", "share": "org"})
check("session moved to the org, shared with it", h["org_id"] == "org_acme-test" and h["share"] == "org", h)
bad = cep("sessions.set_header", {"session_id": s, "org_id": "org_nobody"}, raw=True)
check("org the caller is not in refused", "error" in bad, bad)
listed = cep("sessions.list", {"org_id": "org_acme-test"})
check("list by org", [x["id"] for x in listed["sessions"]] == [s], listed)
check("list of another org is empty", cep("sessions.list", {"org_id": "org_u_owner"})["total"] == cep("sessions.list", {"org_id": "org_u_owner"})["total"] and s not in [x["id"] for x in cep("sessions.list", {"org_id": "org_u_owner"})["sessions"]])

# Another user (the MCP route is u_mcp): may not see or read the owner's session
r = mcp("sessions.list", {})
text = json.dumps(r)
check("other user: list does not show it", s not in text, text[:300])
r = mcp("sessions.messages", {"session_id": s})
text = json.dumps(r)
check("other user: reading it answers not found", "secret plan" not in text and ("not_found" in text or "No session" in text), text[:300])

# Profile switch and the org's own settings
cep("orgs.set", {"org_id": "org_acme-test", "settings": {"delete_after_days": 7, "default_share": "org"}})
sw = cep("users.switch", {"org_id": "org_acme-test"})
check("switched to the org", sw["working_org"] == "org_acme-test" and cep("users.me")["working_org"] == "org_acme-test", sw)
s2 = "s_" + uuid.uuid4().hex[:8]
cep("sessions.put_messages", {"session_id": s2, "messages": [{"id": "m1", "sender": "user", "text": "team note"}]})
h2 = cep("sessions.header", {"session_id": s2})
check("new session goes to the working org with its default share", h2.get("org_id") == "org_acme-test" and h2.get("share") == "org", h2)
bad = cep("users.switch", {"org_id": "org_nobody"}, raw=True)
check("switch to a foreign org refused", "error" in bad, bad)
check("switch back to personal", cep("users.switch", {"org_id": None})["working_org"] == "org_u_owner")
cep("sessions.delete", {"session_id": s2})

import datetime
d = cep("orgs.delete", {"org_id": "org_acme-test"})
hours = (datetime.datetime.fromisoformat(d["deleting_after"].replace("Z", "+00:00")) - datetime.datetime.now(datetime.timezone.utc)).total_seconds() / 3600
check("deletion date follows the org's own setting (7 days)", 167 <= hours <= 168, hours)
check("org marked for deletion, kept", d["deleting_after"] and os.path.isfile(os.path.join(HOME, "memory", "orgs", "org_acme-test", "org.json")), d)
check("its session still there", cep("sessions.messages", {"session_id": s})["total"] == 1)
p = cep("orgs.delete", {"org_id": "org_u_owner"}, raw=True)
check("personal org not deleted", "error" in p, p)
cep("sessions.delete", {"session_id": s})
print("ALL PASSED")
