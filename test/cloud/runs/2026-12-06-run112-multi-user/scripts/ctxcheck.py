"""Run 112: is the soak's context error the slot path's? Sends one request as long as the soak's longest (300
'noteNNN' words, about 1,160 tokens) to the running Engine and prints the answer or the error.
Usage: python ctxcheck.py <model id> <tag>"""
import json, sys, urllib.error, urllib.request
words = " ".join(f"note{i % 1000}" for i in range(300))
body = {"model": sys.argv[1], "temperature": 0, "think_mode": "off", "max_tokens": 32,
        "messages": [{"role": "user", "content": f"{words} Write about topic 7."}]}
req = urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
try:
    d = json.loads(urllib.request.urlopen(req, timeout=600).read())
    print(json.dumps({"tag": sys.argv[2], "ok": True, "prompt_tokens": d.get("usage", {}).get("prompt_tokens")}))
except urllib.error.HTTPError as e:
    print(json.dumps({"tag": sys.argv[2], "ok": False, "http": e.code, "body": e.read().decode(errors="replace")[:300]}))
