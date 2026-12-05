"""Run 103/104 end to end: embeddings through a running Engine (isolated CLUAIZ_HOME, port 8011; never 8000,
never ~/.cluaiz). Two small GGUF embedding models pulled into <TEMP>/cluaiz-run104/models by `cluaiz pull`
(bge-small-en-v1.5 Q4_K_M, all-MiniLM-L6-v2 Q4_K_M) are copied into each test home.

Checks: the queue embeds App messages; search finds them by meaning; edits, deletions and documents;
another user's sessions and notes stay out of its search; a model change reindexes while search keeps
answering; a restart embeds nothing again; a big session (BIG messages) and the per-minute limit.
Usage: python e2e_embeddings.py [BIG]"""
import json
import os
import sys
import time
from engine import Engine, check, summary
from e2e_embeddings_lib import home_with_models, BGE, MINI

BIG = int(sys.argv[1]) if len(sys.argv) > 1 else 2000


def msgs(prefix, texts):
    return [{"id": f"{prefix}{i}", "sender": "user" if i % 2 == 0 else "ai", "text": t} for i, t in enumerate(texts)]


def wait_idle(e, session=None, timeout=600, token=None):
    """Waits until every source of the session has a vector of its model for each chunk (without a
    session: until the queue has had two quiet looks in a row)"""
    start = time.time()
    quiet = 0
    while time.time() - start < timeout:
        s = e.call("embeddings.status", {"session_id": session} if session else {}, token=token)
        q = s["queue"]
        if session:
            cov = s.get("session") or {}
            if cov and all(c["embedded"] == c["chunks"] and c["serving"] == c["model"] for c in cov.values()):
                return time.time() - start, s
        else:
            quiet = quiet + 1 if q["state"] == "idle" and q["sessions_waiting"] == 0 else 0
            if quiet >= 3:
                return time.time() - start, s
        time.sleep(0.5)
    raise RuntimeError("queue did not finish: " + json.dumps(s)[:500])


def top(e, query, **kw):
    r = e.call("embeddings.search", dict({"query": query, "k": 3, "min_score": -1}, **kw))["results"]
    return r


FACTS = [
    "Deploys go to port 8011 on the staging box.",
    "Fine. Anything else?",
    "My daughter's birthday is on the 14th of March.",
    "Noted.",
    "The database backups run every night at 2 am.",
    "Okay.",
    "I prefer green tea over coffee in the evening.",
    "Got it.",
]

settings = json.loads(os.environ.get("RUN_EMBEDDINGS") or '{"mode": "always", "device": "cpu", "idle_after_seconds": 0}')
settings["model"] = BGE
e = home_with_models("e2e", settings).start()
try:
    s1 = e.call("sessions.create", {"title": "facts"})["id"]
    s2 = e.call("sessions.create", {"title": "other"})["id"]
    e.call("sessions.put_messages", {"session_id": s1, "messages": msgs("a", FACTS)})
    e.call("sessions.put_messages", {"session_id": s2, "messages": msgs("b", ["We talked about football results.", "Yes, the match ended 2-1."])})
    took, status = wait_idle(e, s1)
    check("queue embedded the App messages", status["session"]["chat"]["embedded"] == len(FACTS), json.dumps(status["session"]))
    print(f"first embedding of {len(FACTS) + 2} messages: {took:.1f} s", flush=True)
    r = top(e, "which port do deploys use?")
    check("search by meaning: port question finds the deploy message", "8011" in (r[0]["text"] or ""), r[0])
    r = top(e, "when is the kid's birthday")
    check("search by meaning: birthday", "14th of March" in (r[0]["text"] or ""), r[0]["text"])
    r = top(e, "football", session_id=s1)
    check("session filter keeps other sessions out", all(x["session"] == s1 for x in r), [x["session"] for x in r])
    # Edit: a new version of a0
    changed = msgs("a", FACTS)
    changed[0]["text"] = "Deploys now go to port 9443 on the production box."
    e.call("sessions.put_messages", {"session_id": s1, "messages": changed})
    wait_idle(e, s1)
    r = top(e, "which port do deploys use?")
    texts = [x["text"] for x in r]
    check("edit: the new text is found, the old one is gone", "9443" in texts[0] and not any("8011" in (t or "") for t in texts), texts)
    # Delete a4 (backups) with replace
    kept = [m for m in changed if m["id"] != "a4"]
    e.call("sessions.put_messages", {"session_id": s1, "messages": kept, "replace": True})
    wait_idle(e, s1)
    r = top(e, "when do backups run?")
    check("delete: the deleted message leaves search", not any("backups" in (x["text"] or "") for x in r), [x["text"] for x in r])
    # Documents
    doc = "# Leave policy\nEveryone gets twenty days of paid leave a year.\n\n# Laptops\nLaptops are replaced every three years."
    e.call("embeddings.put_document", {"session_id": s1, "ref": "handbook.md", "text": doc})
    wait_idle(e, s1)
    r = top(e, "how many vacation days do I get", sources=["document"])
    check("document: found by section", r and "twenty days" in (r[0]["text"] or "") and r[0]["item"] == "handbook.md", r[:1])
    e.call("embeddings.remove_document", {"session_id": s1, "ref": "handbook.md"})
    r = top(e, "how many vacation days do I get", sources=["document"])
    check("document removed: gone from search", r == [], r)
    got = e.call("embeddings.get", {"session_id": s1, "target": top(e, "green tea")[0]["target"], "include_vector": True})["vectors"]
    check("embeddings.get: one f16 vector of 384 dims", len(got) == 1 and got[0]["dims"] == 384 and len(got[0]["vector"]) == 384, {k: got[0][k] for k in ("model", "dims", "live")})

    # Another user: its own session; it never sees the owner's sessions
    alice = e.call("tokens.create", {"name": "alice"})["token"]
    s3 = e.call("sessions.create", {"title": "alice"}, token=alice)["id"]
    e.call("sessions.put_messages", {"session_id": s3, "messages": msgs("c", ["Alice keeps her bike in the garage."])}, token=alice)
    wait_idle(e, s3, token=alice)
    r = e.call("embeddings.search", {"query": "which port do deploys use?", "k": 5, "min_score": -1}, token=alice)["results"]
    check("org isolation: alice sees only her session", r and all(x["session"] == s3 for x in r), [x["session"] for x in r])
    r = e.call("embeddings.search", {"query": "where is the bike", "k": 5, "min_score": -1})["results"]
    check("org isolation: the owner does not see alice's session", all(x["session"] != s3 for x in r), [x["session"] for x in r])
    denied = e.call("embeddings.search", {"query": "x", "session_id": s1}, token=alice, raw=True)
    check("alice naming the owner's session is refused", "session_not_found" in json.dumps(denied), json.dumps(denied)[:120])

    # Model change: reindex in the background, search keeps answering
    before = e.call("embeddings.status")["sources"]["chat"]["model"]
    # One text a minute, so the reindex is slow enough to search in the middle of it
    e.call("config.set", {"section": "embeddings", "patch": {"model": MINI, "max_texts_per_minute": 1, "small_max_texts_per_minute": 1}})
    after = e.call("embeddings.status")["sources"]["chat"]["model"]
    check("model change: the source's model key changes", before != after and after.startswith(MINI), f"{before} -> {after}")
    time.sleep(3)
    cov = e.call("embeddings.status", {"session_id": s1})["session"]["chat"]
    r = top(e, "which port do deploys use?", session_id=s1)
    check("during reindex: search still answers from the old model", r and "9443" in (r[0]["text"] or "") and r[0]["model"] == before, {"serving": cov["serving"], "embedded": cov["embedded"], "hit_model": r[0]["model"] if r else None})
    e.call("config.set", {"section": "embeddings", "patch": {"max_texts_per_minute": 600, "small_max_texts_per_minute": 120}})
    wait_idle(e, s1)
    cov = e.call("embeddings.status", {"session_id": s1})["session"]["chat"]
    r = top(e, "which port do deploys use?", session_id=s1)
    check("after reindex: the new model serves", cov["serving"] == after and r[0]["model"] == after and "9443" in r[0]["text"], {"serving": cov["serving"], "text": r[0]["text"]})
    embedded_before_restart = e.call("embeddings.status")["queue"]["texts_embedded"]
finally:
    e.stop()

# Restart: nothing is embedded again
e2 = Engine("e2e", fresh=False).start()
try:
    took, status = wait_idle(e2)
    check("restart: the queue reads every session and embeds nothing again", status["queue"]["texts_embedded"] == 0, status["queue"])
    r = top(e2, "which port do deploys use?")
    check("restart: search answers at once", r and "9443" in r[0]["text"], r[:1])
    print(f"restart rescan of {status['queue']['sessions_checked']} sessions: {took:.1f} s", flush=True)

    # Big session
    big = e2.call("sessions.create", {"title": "big"})["id"]
    topics = ["invoices", "the garden", "a trip to Goa", "the printer", "tax forms", "cricket", "a new laptop", "the kitchen sink"]
    texts = [f"Message {i}: a note about {topics[i % len(topics)]} number {i}." for i in range(BIG)]
    texts[BIG // 2] = "The spare house key is under the blue flower pot."
    t0 = time.time()
    e2.call("sessions.put_messages", {"session_id": big, "messages": msgs("x", texts)})
    took, status = wait_idle(e2, big, timeout=3600)
    rate = BIG / took if took else 0
    check(f"big session: {BIG} messages embedded", status["session"]["chat"]["embedded"] == BIG, status["session"]["chat"])
    print(f"big session: {BIG} messages in {took:.1f} s = {rate:.1f} texts/s (model {status['session']['chat']['model']}, {os.environ.get('RUN_LABEL', 'see SUMMARY for the build')}); queue {json.dumps(status['queue'])}", flush=True)
    lat = []
    for _ in range(10):
        t = time.time()
        r = top(e2, "where is the spare key?", session_id=big)
        lat.append((time.time() - t) * 1000)
    lat.sort()
    check("big session: the needle is found", "flower pot" in r[0]["text"], r[0]["text"])
    print(f"big session search ({BIG} vectors): p50 {lat[4]:.0f} ms, max {lat[-1]:.0f} ms (includes embedding the query)", flush=True)

    # Rate limit
    e2.call("config.set", {"section": "embeddings", "patch": {"max_texts_per_minute": 60, "small_max_texts_per_minute": 60, "batch_size": 8}})
    lim = e2.call("sessions.create", {"title": "limited"})["id"]
    e2.call("sessions.put_messages", {"session_id": lim, "messages": msgs("r", [f"rate test line {i}" for i in range(100)])})
    t = time.time()
    samples = []
    for _ in range(9):
        time.sleep(15)
        samples.append((round(time.time() - t), e2.call("embeddings.status", {"session_id": lim})["session"]["chat"]["embedded"]))
    print(f"rate limit 60/min, (seconds, texts embedded): {samples}", flush=True)
    done = samples[-1][1]
    # 135 s at 60 a minute: at most three windows of 60 (the first may be partly used), and progress
    check("rate limit: 60 texts a minute at most, and it keeps going", 0 < done <= 180 and all(b[1] - a[1] <= 68 for a, b in zip(samples, samples[4:])), samples)
finally:
    e2.stop()
summary()
