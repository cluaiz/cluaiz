"""Run 104: kill -9 of the Engine while the embedding queue is in the middle of a session, then a restart.
Expected: every message ends with exactly one vector of the model (no lost and no duplicate
(target, chunk, model) lines in the session log). Usage: python crash_test.py [N]"""
import collections
import glob
import json
import os
import sys
import time
from engine import Engine, check, summary
from e2e_embeddings_lib import home_with_models, BGE

N = int(sys.argv[1]) if len(sys.argv) > 1 else 1500


def embedded(e, sid):
    return e.call("embeddings.status", {"session_id": sid})["session"].get("chat", {}).get("embedded", 0)


e = home_with_models("crash", {"model": BGE, "mode": "always", "idle_after_seconds": 0, "max_texts_per_minute": 0, "device": "cpu"}).start()
sid = e.call("sessions.create", {"title": "crash"})["id"]
e.call("sessions.put_messages", {"session_id": sid, "messages": [{"id": f"m{i}", "sender": "user", "text": f"crash test line {i} about item {i % 13}"} for i in range(N)]})
start = time.time()
while embedded(e, sid) < N // 4 and time.time() - start < 900:
    time.sleep(0.2)
at_kill = embedded(e, sid)
e.proc.kill()  # SIGKILL on Linux, TerminateProcess on Windows: no shutdown code runs
e.proc.wait()
e.proc = None
print(f"killed with {at_kill} of {N} embedded", flush=True)
check("the kill came in the middle of the session", 0 < at_kill < N, at_kill)

e2 = Engine("crash", fresh=False).start()
try:
    start = time.time()
    while embedded(e2, sid) < N and time.time() - start < 1800:
        time.sleep(1)
    done = embedded(e2, sid)
    print(f"after restart: {done} of {N} in {time.time() - start:.0f} s", flush=True)
    check("after the restart every message has a vector", done == N, done)
finally:
    e2.stop()

lines = []
for path in glob.glob(os.path.join(e2.home, "memory", "sessions", "*", "events*.jsonl")):
    for line in open(path, encoding="utf-8"):
        try:
            lines.append(json.loads(line))
        except ValueError:
            pass
vectors = collections.Counter((l["target"], l["chunk"], l["model"]) for l in lines if l.get("session") == sid and l.get("kind") == "embedding")
dups = sum(c - 1 for c in vectors.values() if c > 1)
print(f"embedding lines: {sum(vectors.values())}, distinct (target, chunk, model): {len(vectors)}, duplicates: {dups}", flush=True)
check("no duplicate vector lines", dups == 0 and len(vectors) == N, {"distinct": len(vectors), "dups": dups})
summary()
