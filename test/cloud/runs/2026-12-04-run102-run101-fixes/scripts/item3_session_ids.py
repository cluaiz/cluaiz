"""Item 3: only ids from sessions.create (and agent path ids made by agents.set) open sessions; a client-made id
is refused with session_not_found and no folder is made. Chat requests, sessions.put_messages, agents.set,
sessions.import (storage external) and a chat request with storage external are checked."""
import json
import os
import urllib.request
from engine import Engine, PORT, check, summary

e = Engine("t3_ids").start()
sessions = os.path.join(e.home, "memory", "sessions")

def folder(sid):
    return os.path.exists(os.path.join(sessions, sid))

def chat(sid, **extra):
    body = {"model": "none", "messages": [{"role": "user", "content": "hi"}], "session_id": sid, **extra}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(),
                                 {"Content-Type": "application/json", "Authorization": "Bearer " + e.session_token()})
    try:
        return 200, urllib.request.urlopen(req, timeout=120).read().decode()[:300]
    except urllib.error.HTTPError as err:
        return err.code, err.read().decode()[:300]

try:
    status, body = chat("client_made_1")
    check("chat request with a client-made id: 404 session_not_found", status == 404 and "session_not_found" in body, f"{status} {body[:120]}")
    check("  no folder made", not folder("client_made_1"))
    status, body = chat("client_made_x", storage="external")
    check("chat request, storage external, client-made id: 404", status == 404 and "session_not_found" in body, f"{status}")
    status, _ = chat("client_made_tmp", storage="none")
    check("chat request, storage none: id not checked (nothing kept)", status != 404, f"{status}")
    check("  no folder made", not folder("client_made_tmp"))

    r = e.call("sessions.put_messages", {"session_id": "client_made_2", "messages": [{"id": "m1", "sender": "user", "text": "hi"}]}, raw=True)
    check("put_messages with a client-made id: session_not_found", r.get("error", {}).get("data", {}).get("type") == "session_not_found" or "session_not_found" in json.dumps(r), json.dumps(r)[:200])
    check("  no folder made", not folder("client_made_2"))

    r = e.call("agents.set", {"session_id": "client_made_3", "name": "poet", "instructions": "Write poems."}, raw=True)
    check("agents.set under a client-made id: session_not_found", "session_not_found" in json.dumps(r), json.dumps(r)[:200])
    check("  no folders made", not folder("client_made_3"))

    r = e.call("sessions.import", {"session_id": "client_made_4", "events": []}, raw=True)
    check("sessions.import (external) with a client-made id: session_not_found", "session_not_found" in json.dumps(r), json.dumps(r)[:200])

    sid = e.call("sessions.create", {})["id"]
    w = e.call("sessions.put_messages", {"session_id": sid, "messages": [{"id": "m1", "sender": "user", "text": "hi"}]})
    check("put_messages with a created id works", w["written"] == 1, w)
    a = e.call("agents.set", {"session_id": sid, "name": "poet", "instructions": "Write poems."})
    check("agents.set with a created id works", a.get("name") == "poet" or "poet" in json.dumps(a), json.dumps(a)[:150])
    status, body = chat(sid + "/agents/poet")
    check("chat request with the agent's path id passes the id check", "session_not_found" not in body, f"{status} {body[:120]}")
    status, body = chat(sid)
    check("chat request with a created id passes the id check (fails later only for the unknown model)", "session_not_found" not in body, f"{status} {body[:120]}")
    status, body = chat(sid, storage="external")
    check("chat request, storage external, created id passes", "session_not_found" not in body, f"{status}")
finally:
    e.stop()
summary()
