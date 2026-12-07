"""Run 115: which requests leave eventfds open in the Engine. Engine on port 8011 (started by the caller, PID
given). Phases, each followed by a count of the process's file descriptors and eventfds:
  tools_seq    : 150 tool-call requests, one at a time
  chat_par_ns  : 160 non-streaming chat requests from 8 clients at once
  chat_par_st  : 160 streaming chat requests from 8 clients at once
  tools_par    : 160 tool-call requests from 8 clients at once
Usage: python3 fd115.py <model id> <engine pid>"""
import json, os, sys, threading, urllib.request
MODEL, PID = sys.argv[1], int(sys.argv[2])
WEATHER = [{"type": "function", "function": {"name": "get_weather", "description": "Weather of a city",
            "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]


def fds():
    names = [os.readlink(f"/proc/{PID}/fd/{f}") for f in os.listdir(f"/proc/{PID}/fd")]
    return {"fds": len(names), "eventfd": sum("eventfd" in n for n in names)}


def call(i, stream=False, tools=False):
    body = {"model": MODEL, "max_tokens": 40, "temperature": 0.7, "seed": i, "think_mode": "off", "stream": stream,
            "messages": [{"role": "user", "content": f"What is the weather in Paris? ({i})" if tools else f"Say a word. ({i})"}]}
    if tools:
        body["tools"] = WEATHER
    req = urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=600) as r:
        r.read()


def par(n, **kw):
    def worker(k):
        for i in range(k, n, 8):
            try:
                call(i, **kw)
            except Exception as e:  # noqa: BLE001
                print("error", str(e)[:120], flush=True)
    th = [threading.Thread(target=worker, args=(k,)) for k in range(8)]
    [t.start() for t in th]
    [t.join() for t in th]


call(0)
print("start", fds(), flush=True)
for i in range(150):
    call(i, tools=True)
print("tools_seq x150", fds(), flush=True)
par(160)
print("chat_par_ns x160", fds(), flush=True)
par(160, stream=True)
print("chat_par_st x160", fds(), flush=True)
par(160, tools=True)
print("tools_par x160", fds(), flush=True)
