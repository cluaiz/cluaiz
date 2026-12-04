"""Item 6: the first write with an unreachable remote store waits connect_timeout_seconds (default 3), not 10 s.
The store points at 10.255.255.1 (not routed: the TCP connect hangs like a database host that is down)."""
import time
from engine import Engine, check, summary

def first_write(name, extra):
    spec = {"kind": "sql", "url": "postgres://u:p@10.255.255.1:5432/db", **extra}
    e = Engine(name, storage={"stores": {"pg": spec}, "default": {"primary": "pg"}}).start()
    try:
        s = e.call("sessions.create", {})["id"]
    except Exception as err:
        s = None
        print("create:", str(err)[:200])
    t = time.time()
    reply = e.call("sessions.put_messages", {"session_id": s or "s_x", "messages": [{"id": "m1", "sender": "user", "text": "hi"}]}, raw=True)
    first = time.time() - t
    t = time.time()
    e.call("sessions.put_messages", {"session_id": s or "s_x", "messages": [{"id": "m2", "sender": "user", "text": "hi"}]}, raw=True)
    second = time.time() - t
    e.stop()
    print(f"{name}: create+first {first:.2f} s, second {second:.2f} s, reply {str(reply)[:160]}")
    return first, second

d1, d2 = first_write("t6_default", {})
check("default: first write within 3 s plus 1.5 s overhead", d1 < 4.5, f"{d1:.2f} s")
# A store never reached since the Engine started is opened again on each call (no outbox yet), so the
# second call also waits: down_for_seconds applies after a first connection (unit test outbox::test_down_for_is_the_store_setting)
print(f"INFO second write to a store never reached: {d2:.2f} s")
o1, _ = first_write("t6_one", {"connect_timeout_seconds": 1})
check("connect_timeout_seconds 1: first write within 2.5 s", o1 < 2.5, f"{o1:.2f} s")
summary()
