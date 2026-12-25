"""What the model process (`serving.isolate_models`) costs per token.

Keeps one server per arm up with the model loaded and asks them in turn, so that an arm is compared with answers
taken seconds before and after it: a busy machine changes the speed by far more than the process does over
minutes. Prints the median of the ratio to the first arm per round, with a 95 % interval (bootstrap over rounds).
Two arms of the same kind show what the method can resolve. Same rules as runner_crash.py: an isolated home,
never port 8000; the arms use the ports from --port up.

    python3 test/engine_regression/runner_speed.py --home <home> --model <id> --slots 1 --rounds 40 \
        base=<cluaiz before>:off off=<cluaiz>:off on=<cluaiz>:on
"""
import argparse, http.client, json, os, random, statistics, subprocess, threading, time

import runner_system as system

p = argparse.ArgumentParser()
p.add_argument("--home", required=True)
p.add_argument("--model", required=True)
p.add_argument("--slots", type=int, default=1)
p.add_argument("--rounds", type=int, default=40)
p.add_argument("--tokens", type=int, default=128)
p.add_argument("--port", type=int, default=8123)
p.add_argument("arms", nargs="+")
A = p.parse_args()
assert 8000 not in range(A.port, A.port + len(A.arms)) and os.path.abspath(A.home) != os.path.expanduser("~/.cluaiz")
SETTINGS = os.path.join(A.home, "config", "settings.json")
BASE = json.load(open(SETTINGS, encoding="utf-8"))


def answer(port, n, out):
    body = {"model": A.model, "messages": [{"role": "user", "content": f"Write a very long story about lighthouse number {n}. Do not stop early."}],
            "max_tokens": A.tokens, "stream": True, "temperature": 0, "think_mode": "off"}
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=300)
    begun = time.perf_counter()
    c.request("POST", "/v1/chat/completions", json.dumps(body), {"content-type": "application/json"})
    times = []
    for line in c.getresponse():
        if line.startswith(b"data: {") and b'"content":"' in line:
            times.append(time.perf_counter())
    out.append((1000 * (times[0] - begun), 1000 * (times[-1] - times[0]) / (len(times) - 1)))


def burst(port, n):
    """One answer per slot at a time: the mean time to the first piece and per piece"""
    out = []
    threads = [threading.Thread(target=answer, args=(port, f"{n}-{k}", out)) for k in range(A.slots)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    assert len(out) == A.slots, "a request failed"
    return [statistics.mean(x[i] for x in out) for i in (0, 1)]


names, servers, results = [arm.split("=")[0] for arm in A.arms], [], []
try:
    for k, arm in enumerate(A.arms):
        exe, isolate = arm.split("=")[1].rsplit(":", 1)
        serving = {"slots": A.slots, **({"isolate_models": True} if isolate == "on" else {})}
        json.dump({**BASE, "serving": serving}, open(SETTINGS, "w"))
        env = dict(os.environ, CLUAIZ_HOME=A.home, CLUAIZ_PORT=str(A.port + k), CLUAIZ_HOST="127.0.0.1", CLUAIZ_LOG_LEVEL="warn")
        servers.append(subprocess.Popen([exe, "serve"], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **system.START))
        while True:
            try:
                c = http.client.HTTPConnection("127.0.0.1", A.port + k, timeout=5)
                c.request("GET", "/v1/models")
                c.getresponse().read()
                break
            except OSError:
                time.sleep(0.1)
        burst(A.port + k, "zero")  # loads the model, with the settings of this arm
        runners = sum(map(system.is_runner, system.children(servers[-1].pid)))
        assert runners == (isolate == "on"), f"{arm}: {runners} model processes"
    for n in range(A.rounds):
        order = list(range(len(names)))
        random.Random(n).shuffle(order)
        got = {k: burst(A.port + k, n) for k in order}
        results.append([got[k] for k in range(len(names))])
finally:
    for server in servers:
        system.interrupt(server.pid)
    for server in servers:
        server.wait(60)
    json.dump(BASE, open(SETTINGS, "w"))

for k, name in enumerate(names):
    ratios = [100 * (r[k][1] / r[0][1] - 1) for r in results]
    draws = sorted(statistics.median(random.choices(ratios, k=len(ratios))) for _ in range(2000))
    first, piece = (statistics.median(r[k][i] for r in results) for i in (0, 1))
    print(f"{name:>5}: first {first:.1f} ms | {piece:.3f} ms per piece | {statistics.median(ratios):+.1f} % (95 %: {draws[50]:+.1f} to {draws[1949]:+.1f}) | "
          f"{len(results)} rounds, {A.slots} slots", flush=True)
