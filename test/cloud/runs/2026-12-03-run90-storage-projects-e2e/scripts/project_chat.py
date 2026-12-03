"""Two chats in two projects at the same time, with a real model: each chat's prompt gets only its own
project's AGENTS.md, and a chat remembers its project for the next request.

Each linked project's AGENTS.md holds a different code word; the model is asked for it."""
import json
import os
import sys
import threading
import urllib.request
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402

T = os.path.dirname(os.path.abspath(__file__))
MODEL = "qwen3-1.7b-iq4xs"


def chat(body):
    headers = {"Content-Type": "application/json", "Authorization": "Bearer " + token()}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), headers)
    return json.loads(urllib.request.urlopen(req, timeout=900).read())


projects = {}
for name, word in (("alpha", "MANGO"), ("beta", "ROCKET")):
    folder = os.path.join(T, f"proj-{name}")
    os.makedirs(folder, exist_ok=True)
    found = cep("projects.link", {"path": folder})["project"]
    agents = os.path.join(found["folder"], ".agents")
    os.makedirs(agents, exist_ok=True)
    with open(os.path.join(agents, "AGENTS.md"), "w", encoding="utf-8") as f:
        f.write(f"The code word of this project is {word}. When asked for the code word, answer with it only.\n")
    projects[name] = (found["id"], word)

results = {}


def ask(name):
    pid, word = projects[name]
    chat_id = f"e2e-{name}-{uuid.uuid4().hex[:6]}"
    body = {"model": MODEL, "session_id": chat_id, "project_id": pid, "max_tokens": 200, "temperature": 0,
            "reasoning_effort": "low", "messages": [{"role": "user", "content": "What is the code word? /no_think"}]}
    r = chat(body)
    results[name] = (chat_id, r["choices"][0]["message"]["content"], r)


threads = [threading.Thread(target=ask, args=(n,)) for n in projects]
for t in threads:
    t.start()
for t in threads:
    t.join()

for name, (pid, word) in projects.items():
    chat_id, answer, raw = results[name]
    other = [w for n, (_, w) in projects.items() if n != name][0]
    check(f"{name}: the answer has its own code word, not the other", word in answer.upper() and other not in answer.upper(), answer.strip()[:120])
    h = cep("memory.header", {"chat_id": chat_id})
    check(f"{name}: the chat header names its project", h.get("project_id") == pid, h)

# The same chat again without project_id: it keeps its project
name = "beta"
chat_id = results[name][0]
r = chat({"model": MODEL, "session_id": chat_id, "max_tokens": 200, "temperature": 0, "reasoning_effort": "low",
          "messages": [{"role": "user", "content": "What is the code word? /no_think"}, {"role": "assistant", "content": results[name][1]},
                       {"role": "user", "content": "Say the code word once more. /no_think"}]})
answer = r["choices"][0]["message"]["content"]
check("a chat keeps its project on the next request", "ROCKET" in answer.upper(), answer.strip()[:120])
# No project: neither word
r = chat({"model": MODEL, "max_tokens": 200, "temperature": 0, "reasoning_effort": "low",
          "messages": [{"role": "user", "content": "What is the code word? /no_think"}]})
answer = r["choices"][0]["message"]["content"].upper()
check("a chat without a project gets no project's code word", "MANGO" not in answer and "ROCKET" not in answer, answer.strip()[:120])
print("FAILED" if check.failed else "ALL PASSED", check.failed)
