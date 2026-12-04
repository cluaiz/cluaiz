"""Saved KV per session after the chat_memory -> session_kv rename (isolated home, port 8011).
Phase argv[1]: save (config, two turns of one session, kv.status), restore (after a server restart:
one more turn, the caller greps the log for the restore line), delete (kv.delete by session_id)."""
import json
import os
import sys
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402

check.failed = 0
MODEL = os.environ.get("MODEL", "qwen3-4b-gguf-Q4_K_M")
S = "s_kv_rename"
HISTORY = os.path.join(HOME, "kv_history.json")


def chat(messages):
    body = {"model": MODEL, "session_id": S, "stream": False, "max_tokens": 200, "think": False, "messages": messages}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(),
                                 {"Content-Type": "application/json", "Authorization": "Bearer " + token()})
    reply = json.loads(urllib.request.urlopen(req, timeout=900).read())
    return reply["choices"][0]["message"].get("content") or ""


phase = sys.argv[1]
if phase == "save":
    kv = cep("config.set", {"section": "kv", "patch": {"enabled": True, "max_disk_gb": 2}})
    print("config kv:", kv)
    settings = json.load(open(os.path.join(HOME, "config", "settings.json"), encoding="utf-8"))
    check("settings.json has session_kv, no chat_memory", "session_kv" in settings and "chat_memory" not in settings, list(settings))
    check("session_kv.max_disk_gb saved", settings["session_kv"]["max_disk_gb"] == 2)
    msgs = [{"role": "user", "content": "My favourite colour is teal. Reply with one word: ok."}]
    msgs.append({"role": "assistant", "content": chat(msgs)})
    msgs.append({"role": "user", "content": "Reply with one word: ok."})
    msgs.append({"role": "assistant", "content": chat(msgs)})
    json.dump(msgs, open(HISTORY, "w"))
    status = cep("kv.status", {})
    ids = [s.get("session_id") for s in status.get("sessions", [])]
    check("kv.status lists the session under sessions[].session_id", S in ids and "chats" not in status, json.dumps(status)[:300])
    check("the KV file is in the session's folder", os.path.isfile(os.path.join(HOME, "memory", "sessions", S, "kv", "memory.kv")))
elif phase == "restore":
    msgs = json.load(open(HISTORY))
    msgs.append({"role": "user", "content": "What is my favourite colour? One word."})
    answer = chat(msgs)
    print("answer:", answer)
    check("answer names teal", "teal" in answer.lower(), answer)
elif phase == "delete":
    r = cep("kv.delete", {"session_id": S})
    check("kv.delete by session_id", r == {"session_id": S, "deleted": True}, r)
    old = cep("kv.delete", {"chat_id": S}, raw=True)
    check("the old chat_id param is refused", "error" in old, json.dumps(old)[:200])
    check("kv.status no longer lists it", S not in [s["session_id"] for s in cep("kv.status", {})["sessions"]])
print("FAILED", check.failed)
