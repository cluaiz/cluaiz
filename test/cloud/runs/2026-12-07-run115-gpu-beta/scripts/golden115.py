"""Run 115: greedy outputs (temperature 0, seed 42) of fixed prompts. Mode "seq": one prompt at a time;
mode "par": all prompts at once (they share the steps when slots > 1). Writes <out>.json {prompt: text}.
Engine on port 8011 (started by the caller). Compare two files with: python3 golden115.py cmp <a> <b>
Usage: python3 golden115.py <out.json> <model id> <seq|par>"""
import json
import sys
import threading
import urllib.request

if sys.argv[1] == "cmp":
    a, b = (json.load(open(p)) for p in sys.argv[2:4])
    same = sum(a[k] == b.get(k) for k in a)
    for k in a:
        if a[k] != b.get(k):
            n = next((i for i, (x, y) in enumerate(zip(a[k], b.get(k) or "")) if x != y), min(len(a[k]), len(b.get(k) or "")))
            print(f"DIFF {k[:50]!r} first difference at char {n}: {a[k][max(0, n - 30):n + 40]!r} vs {(b.get(k) or '')[max(0, n - 30):n + 40]!r}")
    print(f"{same}/{len(a)} SAME")
    sys.exit(0)

OUT, MODEL, MODE = sys.argv[1:4]
PROMPTS = ["Explain how a bicycle gear works in five sentences.", "Write a Python function that checks if a number is prime.",
           "List the first ten prime numbers and their sum.", "Translate 'The library opens at nine' into French and Spanish.",
           "Write a haiku about winter tea.", "What is the capital of Australia, and why not Sydney?",
           "Give three tips for a job interview.", "Describe the water cycle for a child."]


def ask(p):
    body = {"model": MODEL, "temperature": 0, "seed": 42, "max_tokens": 200, "think_mode": "off",
            "messages": [{"role": "user", "content": p}]}
    req = urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=900) as r:
        return json.loads(r.read())["choices"][0]["message"].get("content") or ""


ask("Say ok.")
out = {}
if MODE == "seq":
    for p in PROMPTS:
        out[p] = ask(p)
else:
    def go(p):
        out[p] = ask(p)
    th = [threading.Thread(target=go, args=(p,)) for p in PROMPTS]
    [t.start() for t in th]
    [t.join() for t in th]
json.dump({p: out[p] for p in PROMPTS}, open(OUT, "w"), indent=1, ensure_ascii=False)
print(OUT, "written", sum(len(v) for v in out.values()), "chars")
