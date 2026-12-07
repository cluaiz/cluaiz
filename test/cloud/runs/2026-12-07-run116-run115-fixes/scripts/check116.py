"""Run 116: end-to-end checks of the four run 115 fixes. Engine on 127.0.0.1:8011, started by run116.sh.
Usage:
  check116.py fd <pid> <chat model> <n>        n chat + n tool requests, one at a time; eventfd and fd counts
  check116.py switch <home> <model a> <model b> <n>   n model switches, 4 users running beside them, and a file
                                              added and removed in model a's folder every 20 ms (each change makes
                                              the next registry read write the registry again); registry fields
  check116.py mtp <model> <users>             one request alone, then <users> at once; t/s and wall time
  check116.py tools <model> <n>               "weather in Paris and Tokyo" with parallel_tool_calls true / absent
Every check prints one JSON line per measurement and a final PASS / FAIL line."""
import json, os, sys, threading, time, urllib.error, urllib.request

URL = "http://127.0.0.1:8011/v1/chat/completions"
WEATHER = {"type": "function", "function": {"name": "get_weather", "description": "Current weather of one city",
           "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}


def post(body, timeout=1800):
    req = urllib.request.Request(URL, json.dumps(body).encode(), {"Content-Type": "application/json"})
    t = time.time()
    try:
        d = json.loads(urllib.request.urlopen(req, timeout=timeout).read())
        return {"ok": True, "wall_s": round(time.time() - t, 2), "data": d}
    except urllib.error.HTTPError as e:
        return {"ok": False, "http": e.code, "body": e.read().decode(errors="replace")[:300]}
    except Exception as e:  # noqa: BLE001
        return {"ok": False, "error": str(e)[:300]}


def fds(pid):
    names = [os.readlink(f"/proc/{pid}/fd/{f}") for f in os.listdir(f"/proc/{pid}/fd")]
    return {"fds": len(names), "eventfd": sum("eventfd" in n for n in names)}


def say(**kw):
    print(json.dumps(kw), flush=True)


def check_fd(pid, model, n):
    chat = {"model": model, "max_tokens": 8, "think_mode": "off", "messages": [{"role": "user", "content": "Say a word."}]}
    tool = {**chat, "max_tokens": 64, "tools": [WEATHER], "messages": [{"role": "user", "content": "Weather in Paris? Use the tool."}]}
    post(chat)
    start = fds(pid)
    say(step="start", **start)
    errors = 0
    for i in range(1, n + 1):
        errors += not post(chat)["ok"]
        errors += not post(tool)["ok"]
        if i % 100 == 0:
            say(step=f"after {i} chat + {i} tool", errors=errors, **fds(pid))
    end = fds(pid)
    ok = end["eventfd"] - start["eventfd"] <= 2 and errors == 0
    print(("PASS" if ok else "FAIL"), f"eventfd {start['eventfd']} -> {end['eventfd']}, fds {start['fds']} -> {end['fds']}, errors {errors}")


def fields(home):
    reg = json.load(open(os.path.join(home, "config", "model_registry.json")))["installed_models"]
    return {k: {"huggingface_repo": v.get("huggingface_repo"), "quantization": (v.get("metadata") or {}).get("quantization"),
                "primary": [f["name"] for f in v.get("files", []) if f.get("is_primary")]} for k, v in sorted(reg.items())}


def check_switch(home, a, b, n):
    before = fields(home)
    say(step="before", registry=before)
    stop = threading.Event()
    user_results = []

    def user(u):
        while not stop.is_set():
            r = post({"model": a, "max_tokens": 32, "think_mode": "off", "messages": [{"role": "user", "content": f"Count to five. ({u})"}]})
            user_results.append(r["ok"] or r.get("http") == 429)
    folder = json.load(open(os.path.join(home, "config", "model_registry.json")))["installed_models"][a]["local_dir"]
    touch = os.path.join(folder, "run116-touch.txt")

    def toggle():
        while not stop.is_set():
            open(touch, "w").write("x")
            time.sleep(0.02)
            os.remove(touch)
            time.sleep(0.02)
    users = [threading.Thread(target=user, args=(u,)) for u in range(4)] + [threading.Thread(target=toggle)]
    [t.start() for t in users]
    switch_ok, results = 0, [None] * n

    def switch(i):
        m = b if i % 2 == 0 else a
        results[i] = post({"model": m, "max_tokens": 4, "think_mode": "off", "messages": [{"role": "user", "content": "hi"}]})
    threads = [threading.Thread(target=switch, args=(i,)) for i in range(n)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    stop.set()
    [t.join() for t in users]
    switch_ok = sum(1 for r in results if r["ok"])
    bad = [r for r in results if not r["ok"]][:3]
    after = fields(home)
    broken = [f for f in os.listdir(os.path.join(home, "config")) if ".broken-" in f or f.endswith(".tmp")]
    say(step="after", registry=after, broken_or_tmp=broken, switches_ok=switch_ok, switches=n, user_ok=sum(user_results), users=len(user_results), failed=bad)
    # A switch answered "Model/configuration changed before execution; retry" (or "No model loaded") when
    # another switch won the race: the designed answer since run 112, not a registry failure
    other = [r for r in results if not r["ok"] and "retry" not in r.get("body", "") and "No model loaded" not in r.get("body", "")]
    ok = after == before and not broken and not other
    print(("PASS" if ok else "FAIL"), f"switches answered {switch_ok}/{n} (other errors {len(other)}), user requests {sum(user_results)}/{len(user_results)}, registry same {after == before}, broken/tmp files {len(broken)}")


def run_one(model, i, max_tokens=200):
    r = post({"model": model, "max_tokens": max_tokens, "temperature": 0, "seed": i, "think_mode": "off",
              "messages": [{"role": "user", "content": f"Write a short story about a lighthouse keeper number {i}."}]})
    if not r["ok"]:
        return r
    d = r["data"]
    return {"ok": True, "wall_s": r["wall_s"], "tokens": d["usage"]["completion_tokens"], "mtp": ((d.get("engine") or {}).get("context") or {}).get("mtp")}


def check_mtp(model, users):
    lone = run_one(model, 0)
    say(step="alone", **lone)
    out = [None] * users
    t = time.time()
    threads = [threading.Thread(target=lambda i=i: out.__setitem__(i, run_one(model, i + 1))) for i in range(users)]
    [x.start() for x in threads]
    [x.join() for x in threads]
    wall = time.time() - t
    tokens = sum(r.get("tokens", 0) for r in out)
    say(step="together", users=users, wall_s=round(wall, 2), total_tokens=tokens, total_tps=round(tokens / wall, 1), each=out)
    serial = lone["wall_s"] * users
    ok = all(r["ok"] for r in out) and wall < 0.8 * serial
    print(("PASS" if ok else "FAIL"), f"{users} users together {wall:.1f} s for {tokens} tokens ({tokens / wall:.1f} t/s); one alone {lone['wall_s']} s x {users} = {serial:.1f} s")


def check_tools(model, n):
    ask = [{"role": "user", "content": "What is the weather in Paris and in Tokyo right now? Call the tool once for each city, both calls in this answer."}]
    summary = {}
    for ptc in (True, None):
        twos = 0
        for s in range(1, n + 1):
            body = {"model": model, "max_tokens": 512, "temperature": 0, "seed": s, "think_mode": "off", "tools": [WEATHER], "messages": ask}
            if ptc:
                body["parallel_tool_calls"] = True
            r = post(body)
            calls = (r["data"]["choices"][0]["message"].get("tool_calls") or []) if r["ok"] else []
            cities = sorted(json.loads(c["function"]["arguments"]).get("city", "") for c in calls) if calls else []
            twos += len(calls) == 2 and len(set(cities)) == 2
            say(parallel_tool_calls=ptc, seed=s, ok=r["ok"], calls=len(calls), cities=cities,
                finish=r["data"]["choices"][0]["finish_reason"] if r["ok"] else r)
        summary["true" if ptc else "absent"] = twos
    ok = summary["true"] >= 1 and summary["true"] > summary["absent"]
    print(("PASS" if ok else "FAIL"), f"two calls for two cities: parallel_tool_calls true {summary['true']}/{n}, absent {summary['absent']}/{n}")


cmd = sys.argv[1]
if cmd == "fd":
    check_fd(int(sys.argv[2]), sys.argv[3], int(sys.argv[4]))
elif cmd == "switch":
    check_switch(sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5]))
elif cmd == "mtp":
    check_mtp(sys.argv[2], int(sys.argv[3]))
elif cmd == "tools":
    check_tools(sys.argv[2], int(sys.argv[3]))
