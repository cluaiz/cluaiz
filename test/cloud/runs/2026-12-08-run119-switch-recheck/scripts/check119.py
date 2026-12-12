"""Run 119: L4 recheck of the model-switch fix. Engine on 127.0.0.1:8011, started by run119.sh.
Usage:
  check119.py fd <pid> <model> <n>            n chat + n tool requests, one at a time; eventfd and fd count every 50
  check119.py switch <home> <small> <moe> <n>  4 users on the small model; n times: switch to the MoE, then back;
                                               FAILs on any failed switch, any user HTTP 500 or non-429 error,
                                               any general.architecture error, registry mismatch, or leftover files.
  check119.py tools <model> <n>                "weather in Paris and Tokyo", parallel_tool_calls true, seeds 1-n,
                                               stream off and on; answers with two calls
Every check prints one JSON line per measurement and a final PASS / FAIL line."""
import json, os, sys, threading, time, urllib.error, urllib.request

URL = "http://127.0.0.1:8011/v1/chat/completions"
WEATHER = {"type": "function", "function": {"name": "get_weather", "description": "Current weather of one city",
           "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}


def post(body, timeout=1800):
    req = urllib.request.Request(URL, json.dumps(body).encode(), {"Content-Type": "application/json"})
    t = time.time()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            raw = r.read().decode(errors="replace")
        return {"ok": True, "wall_s": round(time.time() - t, 2), "raw": raw}
    except urllib.error.HTTPError as e:
        return {"ok": False, "http": e.code, "body": e.read().decode(errors="replace")[:400]}
    except Exception as e:  # noqa: BLE001
        return {"ok": False, "error": str(e)[:300]}


def fds(pid):
    names = []
    for f in os.listdir(f"/proc/{pid}/fd"):
        try:
            names.append(os.readlink(f"/proc/{pid}/fd/{f}"))
        except OSError:
            pass
    return {"fds": len(names), "eventfd": sum("eventfd" in n for n in names)}


def say(**kw):
    print(json.dumps(kw), flush=True)


def check_fd(pid, model, n):
    chat = {"model": model, "max_tokens": 8, "think_mode": "off", "messages": [{"role": "user", "content": "Say a word."}]}
    tool = {**chat, "max_tokens": 64, "tools": [WEATHER], "messages": [{"role": "user", "content": "Weather in Paris? Use the tool."}]}
    post(chat)
    start = fds(pid)
    say(step="start (after one warm-up chat)", **start)
    errors, samples = 0, []
    for kind, body in (("chat", chat), ("tool", tool)):
        for i in range(1, n + 1):
            r = post(body)
            if not r["ok"]:
                errors += 1
                if errors <= 3:
                    say(error=r)
            if i % 50 == 0:
                s = fds(pid)
                samples.append(s["eventfd"])
                say(step=f"after {i} {kind}", errors=errors, **s)
    end = fds(pid)
    ok = max(samples) - start["eventfd"] <= 2 and errors == 0
    print(("PASS" if ok else "FAIL"), f"eventfd {start['eventfd']} -> {end['eventfd']} (max {max(samples)}), fds {start['fds']} -> {end['fds']}, errors {errors}")


def fields(home):
    reg = json.load(open(os.path.join(home, "config", "model_registry.json")))["installed_models"]
    return {k: {"huggingface_repo": v.get("huggingface_repo"), "quantization": (v.get("metadata") or {}).get("quantization"),
                "files": sorted((f["name"], bool(f.get("is_primary"))) for f in v.get("files", [])),
                "local_dir": v.get("local_dir")} for k, v in sorted(reg.items())}


def check_switch(home, small, moe, n):
    before = fields(home)
    say(step="before", registry=before)
    stop = threading.Event()
    users = []

    def user(u):
        while not stop.is_set():
            r = post({"model": small, "max_tokens": 32, "think_mode": "off", "messages": [{"role": "user", "content": f"Count to five. ({u})"}]})
            users.append(r)
            if not r["ok"]:
                time.sleep(0.5)
    ts = [threading.Thread(target=user, args=(u,)) for u in range(4)]
    [t.start() for t in ts]
    arch, sw = 0, []
    for i in range(n):
        time.sleep(3)
        for m in (moe, small):
            r = post({"model": m, "max_tokens": 8, "think_mode": "off", "messages": [{"role": "user", "content": "Name a planet."}]})
            bad = "general.architecture" in json.dumps(r)
            arch += bad
            sw.append(r["ok"])
            say(round=i + 1, model=m, ok=r["ok"], wall_s=r.get("wall_s"), http=r.get("http"), body=(r.get("body") or r.get("error") or "")[:300], no_arch=bad)
    stop.set()
    [t.join() for t in ts]
    uarch = sum("general.architecture" in json.dumps(r) for r in users)
    ufail = [r for r in users if not r["ok"]]
    u429 = sum(1 for r in ufail if r.get("http") == 429)
    u500 = sum(1 for r in ufail if r.get("http") == 500)
    uother = len(ufail) - u429 - u500
    after = fields(home)
    leftovers = [f for f in os.listdir(os.path.join(home, "config")) if ".broken-" in f or f.endswith(".tmp")]
    say(step="after", registry_same=after == before, leftovers=leftovers, user_requests=len(users),
        user_failed=len(ufail), user_429=u429, user_500=u500, user_other_err=uother,
        user_fail_examples=[(r.get("http"), (r.get("body") or r.get("error") or "")[:200]) for r in ufail[:5]])
    if after != before:
        say(step="after_registry", registry=after)
    ok = all(sw) and u500 == 0 and uother == 0 and arch == 0 and uarch == 0 and after == before and not leftovers
    print(("PASS" if ok else "FAIL"), f"switch requests ok {sum(sw)}/{len(sw)}, 'general.architecture' errors {arch + uarch}, "
          f"user requests {len(users) - len(ufail)}/{len(users)} ok (429={u429}, 500={u500}, other={uother}), "
          f"registry same {after == before}, leftovers {len(leftovers)}")
    if not ok:
        sys.exit(1)


def calls_of(r, stream):
    if not r["ok"]:
        return None, []
    if not stream:
        d = json.loads(r["raw"])
        return d["choices"][0]["finish_reason"], d["choices"][0]["message"].get("tool_calls") or []
    calls, finish = {}, None
    for line in r["raw"].splitlines():
        line = line.strip()
        if not line.startswith("data:") or line == "data: [DONE]":
            continue
        d = json.loads(line[5:])
        ch = (d.get("choices") or [{}])[0]
        finish = ch.get("finish_reason") or finish
        for tc in (ch.get("delta") or {}).get("tool_calls") or []:
            c = calls.setdefault(tc.get("index", 0), {"function": {"name": "", "arguments": ""}})
            fn = tc.get("function") or {}
            c["function"]["name"] += fn.get("name") or ""
            c["function"]["arguments"] += fn.get("arguments") or ""
    return finish, [calls[k] for k in sorted(calls)]


def check_tools(model, n):
    ask = [{"role": "user", "content": "What is the weather in Paris and in Tokyo right now? Call the tool once for each city, both calls in this answer."}]
    res = {}
    for stream in (False, True):
        twos = 0
        for s in range(1, n + 1):
            body = {"model": model, "max_tokens": 512, "temperature": 0, "seed": s, "think_mode": "off", "tools": [WEATHER],
                    "messages": ask, "parallel_tool_calls": True, "stream": stream}
            r = post(body)
            finish, calls = calls_of(r, stream)
            try:
                cities = sorted(json.loads(c["function"]["arguments"]).get("city", "") for c in calls)
            except Exception:  # noqa: BLE001
                cities = ["<bad json>"]
            two = len(calls) == 2 and len(set(cities)) == 2
            twos += two
            say(model=model, stream=stream, seed=s, ok=r["ok"], calls=len(calls), cities=cities, finish=finish, err=None if r["ok"] else r)
        res["stream_" + ("on" if stream else "off")] = twos
    ok = res["stream_off"] >= 1 and res["stream_on"] >= 1
    print(("PASS" if ok else "FAIL"), f"{model}: two calls stream off {res['stream_off']}/{n}, stream on {res['stream_on']}/{n}")


cmd = sys.argv[1]
if cmd == "fd":
    check_fd(int(sys.argv[2]), sys.argv[3], int(sys.argv[4]))
elif cmd == "switch":
    check_switch(sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5]))
elif cmd == "tools":
    check_tools(sys.argv[2], int(sys.argv[3]))
