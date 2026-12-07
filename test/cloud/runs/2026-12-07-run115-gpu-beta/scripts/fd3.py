"""Run 115: which request field leaves one eventfd open per request. 50 requests one at a time per variant
(max_tokens 8, think_mode off), the Engine's eventfd count after each variant.
Usage: python3 fd3.py <model id> <engine pid>"""
import json, os, sys, urllib.request
MODEL, PID = sys.argv[1], int(sys.argv[2])


def eventfds():
    return sum("eventfd" in os.readlink(f"/proc/{PID}/fd/{f}") for f in os.listdir(f"/proc/{PID}/fd"))


def call(extra, i):
    body = {"model": MODEL, "max_tokens": 8, "think_mode": "off", "messages": [{"role": "user", "content": f"Say a word. ({i})"}], **extra}
    req = urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    urllib.request.urlopen(req, timeout=600).read()


call({}, 0)
print("start", eventfds(), flush=True)
for name, extra in [("plain", {}), ("temperature 0", {"temperature": 0}), ("temperature 0.7", {"temperature": 0.7}),
                    ("seed", {"seed": 7}), ("seed per request", None), ("stream", {"stream": True})]:
    for i in range(50):
        call(extra if extra is not None else {"seed": i}, i)
    print(f"{name:18} x50 eventfd={eventfds()}", flush=True)
