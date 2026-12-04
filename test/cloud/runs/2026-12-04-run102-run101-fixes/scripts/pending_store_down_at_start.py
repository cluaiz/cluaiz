"""Pending fix: a remote store that is down when the Engine starts. The session was written before; the Engine
restarts while the store (plugin_store.py, port 8791) is down. A write is queued in the outbox and reaches the
store once it is up; calls do not each wait for a connection."""
import json
import os
import subprocess
import sys
import time
import urllib.request
from engine import Engine, check, summary

PLUGIN = 8791
HERE = os.path.dirname(os.path.abspath(__file__))
srv = subprocess.Popen([sys.executable, os.path.join(HERE, "plugin_store.py"), str(PLUGIN)])
time.sleep(1)

def plugin(path, post=False):
    req = urllib.request.Request(f"http://127.0.0.1:{PLUGIN}{path}", data=b"" if post else None, method="POST" if post else "GET")
    return json.loads(urllib.request.urlopen(req, timeout=10).read())

storage = {"stores": {"pg": {"kind": "plugin", "url": f"http://127.0.0.1:{PLUGIN}/", "down_for_seconds": 2}}, "default": {"primary": "pg"}}
e = Engine("tp_start", storage=storage).start()
try:
    sid = e.call("sessions.create", {})["id"]
    e.call("sessions.put_messages", {"session_id": sid, "messages": [{"id": "m0", "sender": "user", "text": "before"}]})
    time.sleep(1)
    e.stop()
    plugin("/down", True)
    e.start()
    times = []
    for i in (1, 2):
        t = time.time()
        r = e.call("sessions.put_messages", {"session_id": sid, "messages": [{"id": f"m{i}", "sender": "user", "text": "while down"}]}, raw=True)
        times.append(time.time() - t)
        print(f"write {i} while down: {json.dumps(r)[:220]} ({times[-1]:.2f} s)")
    check("a write after a restart with the store down is accepted (queued)", "result" in r and r["result"]["written"] == 1, r.get("error"))
    check("calls while down do not wait for a connection", max(times) < 1.5, [round(x, 2) for x in times])
    plugin("/up", True)
    for _ in range(40):
        time.sleep(0.5)
        if plugin("/")["events"].get(sid, 0) >= 3:
            break
    n = plugin("/")["events"].get(sid, 0)
    check("the queued writes reach the store when it is up", n == 3, n)
finally:
    e.stop()
    srv.terminate()
summary()
