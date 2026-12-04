"""Org removal after its deletion date (isolated home, port 8011). Phase argv[1]:
before: an org with delete_after_days 0 and another with the default, a session (with an agent) in
each, both orgs deleted; after (the caller restarts the server, the job runs at start): the first
org and its session are gone, the second is still marked and kept, users stay."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check  # noqa: E402

check.failed = 0
MEM = os.path.join(HOME, "memory")
phase = sys.argv[1]

if phase == "before":
    for org, days in (("org_gone", 0), ("org_kept", None)):
        cep("orgs.create", {"name": org, "org_id": org})
        if days is not None:
            cep("orgs.set", {"org_id": org, "settings": {"delete_after_days": days}})
        session = "s_" + org
        cep("sessions.set_header", {"session_id": session, "title": org, "org_id": org})
        cep("sessions.put_messages", {"session_id": session, "messages": [{"id": "m1", "role": "user", "content": "hello"}]})
        cep("agents.set", {"session_id": session, "name": "helper", "instructions": "Help."})
        deleted = cep("orgs.delete", {"org_id": org})
        print(org, "deleting_after", deleted.get("deleting_after"))
        check(org + " session folder exists", os.path.isdir(os.path.join(MEM, "sessions", session)))
else:
    check("org_gone folder removed", not os.path.exists(os.path.join(MEM, "orgs", "org_gone")))
    check("org_gone session removed (agents with it)", not os.path.exists(os.path.join(MEM, "sessions", "s_org_gone")))
    check("org_kept still there (30 days default)", os.path.isfile(os.path.join(MEM, "orgs", "org_kept", "org.json")))
    check("org_kept session still there", os.path.isdir(os.path.join(MEM, "sessions", "s_org_kept")))
    check("the owner user stays", os.path.isfile(os.path.join(MEM, "users", "u_owner", "user.json")))
    listed = [s["id"] for s in cep("sessions.list", {})["sessions"]]
    check("sessions.list has no s_org_gone", "s_org_gone" not in listed and "s_org_kept" in listed, listed)
print("FAILED", check.failed)
