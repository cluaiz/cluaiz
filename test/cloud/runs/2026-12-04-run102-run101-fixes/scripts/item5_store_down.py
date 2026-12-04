"""Item 5: while the remote primary is down, sessions.put_messages queues only the changes (run 101: 12 events
in the database instead of 7). Remote primary = plugin_store.py on port 8790, switched down and up."""
import json
import os
import subprocess
import sys
import time
import urllib.request
from engine import Engine, check, summary

PLUGIN = 8790
HERE = os.path.dirname(os.path.abspath(__file__))
srv = subprocess.Popen([sys.executable, os.path.join(HERE, "plugin_store.py"), str(PLUGIN)])
time.sleep(1)

def plugin(path, post=False):
    req = urllib.request.Request(f"http://127.0.0.1:{PLUGIN}{path}", data=b"" if post else None, method="POST" if post else "GET")
    return json.loads(urllib.request.urlopen(req, timeout=10).read())

e = Engine("t5_down", storage={"stores": {"pg": {"kind": "plugin", "url": f"http://127.0.0.1:{PLUGIN}/", "down_for_seconds": 2}}, "default": {"primary": "pg"}}).start()
try:
    sid = e.call("sessions.create", {})["id"]
    msgs = [{"id": f"m{i}", "sender": "user", "text": f"message {i}"} for i in range(5)]
    e.call("sessions.put_messages", {"session_id": sid, "messages": msgs})
    time.sleep(1)
    base = plugin("/")["events"].get(sid, 0)
    check("5 messages reached the remote store", base == 5, base)
    plugin("/down", True)
    msgs += [{"id": "m5", "sender": "user", "text": "message 5"}, {"id": "m6", "sender": "user", "text": "message 6"}]
    t = time.time()
    r = e.call("sessions.put_messages", {"session_id": sid, "messages": msgs}, raw=True)
    print("while down:", json.dumps(r)[:200], f"{time.time() - t:.2f} s")
    check("while down the call is accepted and writes only the 2 new messages", r.get("result", {}).get("written") == 2, r.get("result"))
    plugin("/up", True)
    for _ in range(40):
        time.sleep(0.5)
        if plugin("/")["events"].get(sid, 0) >= 7:
            break
    time.sleep(1)
    n = plugin("/")["events"].get(sid, 0)
    check("after the store is back it has 7 events, not 12", n == 7, n)
    page = e.call("sessions.messages", {"session_id": sid})
    check("the App view has 7 messages", page["total"] == 7, page["total"])
finally:
    e.stop()
    srv.terminate()
summary()
