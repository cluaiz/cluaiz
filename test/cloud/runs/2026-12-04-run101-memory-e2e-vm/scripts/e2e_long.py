"""Run 101 test 3: a session and an agent session past several 8 MiB segments (sessions.put_messages).
PHASE=fill: writes; PHASE=after_restart: append time and pages after an Engine restart."""
import glob, json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check  # noqa: E402

S = "s_long_101"
SESSIONS = [S, S + "/agents/worker"]
TEXT = "long chat words " * 230  # ~3.7 KB, under the 8 KiB blob limit
folder = lambda s: os.path.join(HOME, "memory", "sessions", *s.split("/"))  # noqa: E731
PHASE = os.environ.get("PHASE", "fill")
N = int(os.environ.get("N", "9000"))

def segs(s):
    return sorted(os.path.basename(p) for p in glob.glob(os.path.join(folder(s), "events*")))

def walk_pages(s):
    t = time.time(); seen, before, pages = [], None, 0
    while True:
        p = cep("sessions.page", {"session_id": s, "before_seq": before, "limit": 5000} if before else {"session_id": s, "limit": 5000})
        pages += 1; seen += [e["seq"] for e in p["events"]]
        if not p["more"] or not p["events"]: break
        before = min(e["seq"] for e in p["events"])
    return seen, pages, time.time() - t

if PHASE == "pages":  # walk every page again (the order inside a page is oldest first)
    for s in SESSIONS:
        seen, pages, sec = walk_pages(s)
        print(f"{s}: first page seqs {seen[:2]}..., {len(seen)} events, {len(set(seen))} unique, {pages} pages, {sec:.2f}s")
        check(f"{s}: sessions.page across segments returns every event once", len(seen) == len(set(seen)) and max(seen) - min(seen) == len(seen) - 1, f"{len(seen)} events")
elif PHASE == "fill":
    cep("agents.set", {"session_id": S, "name": "worker", "description": "Does long jobs", "instructions": "Work.", "tools": "none"})
    for s in SESSIONS:
        t0 = time.time(); times = []
        for b in range(0, N, 500):
            msgs = [{"id": f"m{i}", "sender": "user", "text": f"{i} {TEXT}"} for i in range(b, min(N, b + 500))]
            t = time.time(); cep("sessions.put_messages", {"session_id": s, "messages": msgs}); times.append(time.time() - t)
        print(f"{s}: wrote {N} messages in {time.time()-t0:.1f}s, batch of 500 min {min(times):.2f}s max {max(times):.2f}s last {times[-1]:.2f}s")
        print(f"{s}: files {segs(s)} sizes {[os.path.getsize(os.path.join(folder(s), f)) for f in segs(s)]}")
        check(f"{s}: closed segments events-000N.jsonl.zst", sum(f.endswith(".zst") for f in segs(s)) >= 3, segs(s))
        check(f"{s}: one folder, same id", os.path.isfile(os.path.join(folder(s), "session.json")))
        seen, pages, sec = walk_pages(s)
        check(f"{s}: sessions.page across segments returns all {N} in order", len(seen) == N and len(set(seen)) == N and max(seen) - min(seen) == N - 1, f"{len(seen)} events, {pages} pages, {sec:.2f}s")
        t = time.time(); p = cep("sessions.page", {"session_id": s, "limit": 50}); print(f"{s}: open (last 50) {1000*(time.time()-t):.1f} ms")
    # retry with the same write_id stores once
    msg = [{"id": "retry1", "sender": "user", "text": "sent twice"}]
    a = cep("sessions.put_messages", {"session_id": S, "messages": msg, "write_id": "w_retry_1"})
    b = cep("sessions.put_messages", {"session_id": S, "messages": msg, "write_id": "w_retry_1"})
    print("retry replies", a, b)
    p = cep("sessions.page", {"session_id": S, "limit": 20})
    check("retry with the same write_id stored once", sum("sent twice" in json.dumps(e) for e in p["events"]) == 1)
else:
    for s in SESSIONS:
        t = time.time(); p = cep("sessions.page", {"session_id": s, "limit": 50}); open_ms = 1000 * (time.time() - t)
        t = time.time(); cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "after_restart", "sender": "user", "text": "after restart"}]}); app_ms = 1000 * (time.time() - t)
        print(f"{s}: after restart open {open_ms:.1f} ms, first append {app_ms:.1f} ms")
        check(f"{s}: append after restart works and continues seq", p["events"] and cep("sessions.page", {"session_id": s, "limit": 1})["events"][0]["seq"] == max(e["seq"] for e in p["events"]) + 1)
    msg = [{"id": "retry1", "sender": "user", "text": "sent twice"}]
    cep("sessions.put_messages", {"session_id": S, "messages": msg, "write_id": "w_retry_1"})
    p = cep("sessions.page", {"session_id": S, "limit": 30})
    check("retry with the same write_id after a restart stored once", sum("sent twice" in json.dumps(e) for e in p["events"]) <= 1)
print("FAILED", check.failed)
