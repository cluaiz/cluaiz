"""Item 4: sessions.put_messages after a restart at 9,000 messages, with the App message index (normal) and
without it (index file removed: the old whole-log read). Same debug build, same session."""
import os
import shutil
import time
from engine import Engine, check, summary

N, BATCH, TEXT = 9000, 500, "x" * 3700
e = Engine("t4_put").start()
sid = e.call("sessions.create", {})["id"]
msgs = []
t = time.time()
for start in range(0, N, BATCH):
    msgs += [{"id": f"m{i}", "sender": "user", "text": f"{i} {TEXT}"} for i in range(start, start + BATCH)]
    e.call("sessions.put_messages", {"session_id": sid, "messages": msgs[-BATCH:]})
print(f"wrote {N} messages in {time.time() - t:.1f} s")

def first_call_after_restart(label, drop_index):
    e.stop()
    if drop_index:
        shutil.rmtree(os.path.join(e.home, "memory", "app_index"), ignore_errors=True)
    e.start()
    one = [{"id": f"new{label}", "sender": "user", "text": "one more"}]
    t = time.time()
    r = e.call("sessions.put_messages", {"session_id": sid, "messages": one})
    ms = (time.time() - t) * 1000
    t = time.time()
    r2 = e.call("sessions.put_messages", {"session_id": sid, "messages": one})
    ms2 = (time.time() - t) * 1000
    print(f"{label}: first call {ms:.0f} ms (written {r['written']}, total {r['total']}), same call again {ms2:.0f} ms (written {r2['written']})")
    return ms, r, r2

old_ms, r_old, _ = first_call_after_restart("without index", True)
new_ms, r_new, r_new2 = first_call_after_restart("with index", False)
check("with the index the first call after a restart is faster", new_ms < old_ms / 3, f"{new_ms:.0f} ms vs {old_ms:.0f} ms")
check("totals agree (index vs whole log)", r_new["total"] == r_old["total"] + 1, f"{r_new['total']} vs {r_old['total']}")
check("a repeated call writes nothing", r_new2["written"] == 0)
full = e.call("sessions.put_messages", {"session_id": sid, "messages": msgs[:10], "replace": True})
check("replace with 10 messages deletes the rest", full["total"] == 10, full)
page = e.call("sessions.messages", {"session_id": sid})
check("sessions.messages (whole-log fold) agrees with the index", page["total"] == 10, page["total"])
e.stop()
summary()
