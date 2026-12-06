"""Run 112: shared steps under the cases that break servers. Engine on port 8011 (started by the caller with
`serving.slots` > 1). Each check prints PASS or FAIL with what it saw; the exit code is the number of FAILs.
1. cancel: 6 streams start; 3 clients close their connection after 5 pieces; the other 3 finish, and right
   after, 6 new requests all answer (the closed ones freed their slots).
2. too long: a prompt longer than one slot's context gets an error while 3 normal requests at the same time
   answer.
3. full queue: with `serving.max_queued` small (set by the caller in MAX_QUEUED), requests beyond slots +
   queue get HTTP 429 `busy` at once, the rest answer.
4. same prompt in parallel: 8 equal requests answer, none empty.
Usage: python edge.py <model id> <slots> <max_queued>"""
import json
import sys
import threading
import time
import urllib.error
import urllib.request

PORT = 8011
MODEL, SLOTS, MAX_QUEUED = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
fails = 0


def post(body, stream=False, close_after=None):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions",
                                 json.dumps({"model": MODEL, "temperature": 0, "think_mode": "off", "stream": stream, **body}).encode(),
                                 {"Content-Type": "application/json"})
    try:
        r = urllib.request.urlopen(req, timeout=1800)
        if not stream:
            d = json.loads(r.read())
            return {"text": d["choices"][0]["message"].get("content") or "", "finish": d["choices"][0].get("finish_reason")}
        pieces = []
        for raw in r:
            line = raw.decode(errors="replace").strip()
            if not line.startswith("data:") or line == "data: [DONE]":
                continue
            d = json.loads(line[5:])
            if "error" in d:
                return {"error": json.dumps(d["error"])[:200]}
            delta = (d.get("choices") or [{}])[0].get("delta") or {}
            if delta.get("content"):
                pieces.append(delta["content"])
            if close_after and len(pieces) >= close_after:
                r.close()
                return {"closed": True, "text": "".join(pieces)}
        return {"text": "".join(pieces)}
    except urllib.error.HTTPError as e:
        return {"http": e.code, "body": e.read().decode(errors="replace")[:200]}
    except Exception as e:  # noqa: BLE001
        return {"error": str(e)[:200]}


def together(bodies):
    out = [None] * len(bodies)

    def go(i):
        out[i] = post(**bodies[i])
    threads = [threading.Thread(target=go, args=(i,)) for i in range(len(bodies))]
    [t.start() for t in threads]
    [t.join() for t in threads]
    return out


def check(name, ok, seen):
    global fails
    fails += not ok
    print(("PASS " if ok else "FAIL ") + name + " | " + json.dumps(seen, ensure_ascii=False)[:600], flush=True)


ask = lambda q, n=60: {"messages": [{"role": "user", "content": q}], "max_tokens": n}  # noqa: E731
post(ask("Say ok.", 4))  # warm-up

# 1. cancel
bodies = [{"body": ask(f"Count from 1 to 200, one number per line. ({i})", 400), "stream": True, "close_after": 5 if i < 3 else None} for i in range(6)]
first = together(bodies)
after = together([{"body": ask(f"Name a colour. ({i})", 10)} for i in range(6)])
check("cancel: closed clients free their slots", all(r.get("closed") for r in first[:3]) and all(r.get("text") for r in first[3:]) and all(r.get("text") for r in after),
      {"first": [{k: (v[:30] if isinstance(v, str) else v) for k, v in r.items()} for r in first], "after": [r.get("text", r)[:20] if isinstance(r.get("text"), str) else r for r in after]})

# 2. too long for one slot
long_prompt = " ".join(f"word{i}" for i in range(6000)) + " Summarise."
res = together([{"body": ask(long_prompt, 20)}] + [{"body": ask(f"Name a fruit. ({i})", 10)} for i in range(3)])
check("too long: an error for it, answers for the others", ("http" in res[0] or "error" in res[0]) and all(r.get("text") for r in res[1:]), res)

# 3. full queue
n = SLOTS + MAX_QUEUED + 4
t0 = time.time()
res = together([{"body": ask(f"Write two sentences about the sea. ({i})", 40)} for i in range(n)])
busy = [r for r in res if r.get("http") == 429]
okd = [r for r in res if r.get("text")]
check("full queue: HTTP 429 beyond slots + queue, answers for the rest", len(busy) >= 1 and len(okd) >= SLOTS and len(busy) + len(okd) == n,
      {"sent": n, "busy": len(busy), "answered": len(okd), "other": [r for r in res if not r.get("text") and r.get("http") != 429][:3], "wall_s": round(time.time() - t0, 1)})

# 4. same prompt in parallel
res = together([{"body": ask("Name three rivers in India.", 40)} for _ in range(8)])
check("same prompt x8: all answer", all(r.get("text") for r in res), {"distinct_texts": len({r.get('text') for r in res}), "first": res[0]})
# 5. model switch while requests run (MODEL2 in the environment): every request answers or gets the error
#    of the path alone ("Model/configuration changed before execution; retry"), never "No model loaded"
import os
m2 = os.environ.get("MODEL2")
if m2:
    def other():
        time.sleep(1.0)
        return post({"model": m2, "messages": [{"role": "user", "content": "Name a planet."}], "max_tokens": 10})
    out = [None] * 5

    def go(i):
        out[i] = other() if i == 3 else post(ask(f"Count from 1 to 60. ({i})", 200))
    threads = [threading.Thread(target=go, args=(i,)) for i in range(5)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    texts = json.dumps(out)
    check("model switch: answers or the path-alone error, never 'No model loaded'", "No model loaded" not in texts and out[3].get("text"),
          [r.get("text", r)[:30] if isinstance(r.get("text"), str) else r for r in out])
print(json.dumps({"fails": fails}))
sys.exit(fails)
