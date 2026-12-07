"""Run 115: edge cases with slots > 1 that run 112's edge.py does not cover. Engine on port 8011 (started by
the caller). Each check prints PASS or FAIL with what it saw; the exit code is the number of FAILs.
  retry  : requests beyond slots + max_queued get HTTP 429 `busy` with a Retry-After header (needs <max_queued>)
  drop   : 4 clients send a streaming request and close the socket before the first token; then slots +
           max_queued requests all answer (the dropped turns freed their slots)
  media  : 3 long text turns run; an image turn sent meanwhile answers and names red; the text turns answer
  mtp    : with CLUAIZ_MTP=on on the server: one turn alone, then slots + 1 turns together; all answer, and the
           `engine.context.mtp` report of each is printed
Usage: python3 edge115.py <check> <model id> <slots> [max_queued]"""
import base64
import io
import json
import socket
import sys
import threading
import time
import urllib.error
import urllib.request

PORT = 8011
CHECK, MODEL, SLOTS = sys.argv[1], sys.argv[2], int(sys.argv[3])
MAX_QUEUED = int(sys.argv[4]) if len(sys.argv) > 4 else 4
fails = 0


def post(body):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions",
                                 json.dumps({"model": MODEL, "temperature": 0, "think_mode": "off", **body}).encode(),
                                 {"Content-Type": "application/json"})
    t = time.time()
    try:
        with urllib.request.urlopen(req, timeout=1800) as r:
            d = json.loads(r.read())
            m = d["choices"][0]["message"]
            ctx = (d.get("engine") or {}).get("context") or {}
            return {"text": m.get("content") or "", "finish": d["choices"][0].get("finish_reason"), "mtp": ctx.get("mtp"),
                    "tps": ((d.get("engine") or {}).get("timings") or {}).get("predicted_per_second"), "wall_s": round(time.time() - t, 2)}
    except urllib.error.HTTPError as e:
        return {"http": e.code, "retry_after": e.headers.get("Retry-After"), "body": e.read().decode(errors="replace")[:200]}
    except Exception as e:  # noqa: BLE001
        return {"error": str(e)[:200]}


def together(fns):
    out = [None] * len(fns)

    def go(i):
        out[i] = fns[i]()
    th = [threading.Thread(target=go, args=(i,)) for i in range(len(fns))]
    [t.start() for t in th]
    [t.join() for t in th]
    return out


def check(name, ok, seen):
    global fails
    fails += not ok
    print(("PASS " if ok else "FAIL ") + name + " | " + json.dumps(seen, ensure_ascii=False)[:1500], flush=True)


ask = lambda q, n=60: {"messages": [{"role": "user", "content": q}], "max_tokens": n}  # noqa: E731
post(ask("Say ok.", 4))  # warm-up / load

if CHECK == "retry":
    n = SLOTS + MAX_QUEUED + 6
    res = together([lambda i=i: post(ask(f"Write three sentences about the sea. ({i})", 80)) for i in range(n)])
    busy = [r for r in res if r.get("http") == 429]
    check("429 busy carries Retry-After", len(busy) >= 1 and all(r.get("retry_after") for r in busy) and len(busy) + len([r for r in res if r.get("text")]) == n,
          {"sent": n, "busy": len(busy), "retry_after_values": sorted({r.get("retry_after") for r in busy}), "busy_body": busy[0]["body"] if busy else None})

elif CHECK == "drop":
    def drop(i):
        body = json.dumps({"model": MODEL, "stream": True, "max_tokens": 400, "temperature": 0, "think_mode": "off",
                           "messages": [{"role": "user", "content": f"Count from 1 to 300. ({i})"}]}).encode()
        s = socket.create_connection(("127.0.0.1", PORT))
        s.sendall(b"POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: "
                  + str(len(body)).encode() + b"\r\n\r\n" + body)
        time.sleep(0.05)
        s.close()
        return {"dropped": True}
    together([lambda i=i: drop(i) for i in range(4)])
    time.sleep(2)
    t0 = time.time()
    after = together([lambda i=i: post(ask(f"Name a colour. ({i})", 12)) for i in range(SLOTS + MAX_QUEUED)])
    check("client disconnect before the first token frees the slot", all(r.get("text") for r in after),
          {"answered": sum(1 for r in after if r.get("text")), "of": len(after), "wall_s": round(time.time() - t0, 1), "sample": after[:2]})

elif CHECK == "media":
    from PIL import Image
    img = Image.new("RGB", (64, 64), (220, 20, 20))
    buf = io.BytesIO()
    img.save(buf, "PNG")
    uri = "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()

    def image():
        time.sleep(1.0)
        return post({"messages": [{"role": "user", "content": [{"type": "text", "text": "What colour is this image? One word."},
                                                               {"type": "image_url", "image_url": {"url": uri}}]}], "max_tokens": 20})
    fns = [lambda i=i: post(ask(f"Count from 1 to 120, one number per line. ({i})", 400)) for i in range(3)] + [image]
    res = together(fns)
    check("image turn alone while text turns run", all(r.get("text") for r in res) and "red" in res[3].get("text", "").lower(),
          {"image": res[3], "text": [{k: (v[:40] if isinstance(v, str) else v) for k, v in r.items()} for r in res[:3]]})

elif CHECK == "mtp":
    lone = post(ask("List the planets of the solar system.", 200))
    res = together([lambda i=i: post(ask(f"List the planets of the solar system. ({i})", 200)) for i in range(SLOTS + 1)])
    check("MTP model: alone and with slots + 1 turns at once, all answer", lone.get("text") and all(r.get("text") for r in res),
          {"lone": {k: lone.get(k) for k in ("mtp", "tps", "wall_s")}, "together": [{k: r.get(k) for k in ("mtp", "tps", "wall_s", "http", "error")} for r in res]})
print(json.dumps({"fails": fails}))
sys.exit(fails)
