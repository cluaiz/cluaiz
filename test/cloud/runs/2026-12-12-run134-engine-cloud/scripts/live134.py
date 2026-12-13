#!/usr/bin/env python3
"""Run 134 live E2E verification on port 8011 with isolated CLUAIZ_HOME."""
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

HOME = pathlib.Path(sys.argv[1]).resolve()
BIN = sys.argv[2]
OUT = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def start_server(home, port, log_path):
    env = os.environ.copy()
    env["CLUAIZ_HOME"] = str(home)
    env["CLUAIZ_PORT"] = str(port)
    env["CLUAIZ_HOST"] = "127.0.0.1"
    env["CLUAIZ_NONINTERACTIVE"] = "1"
    f = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([BIN, "serve"], env=env, stdout=f, stderr=subprocess.STDOUT)
    for _ in range(120):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=2) as r:
                if r.status == 200:
                    return p, f
        except Exception:
            time.sleep(0.5)
    p.kill()
    raise RuntimeError(f"Server failed to start on port {port}")


def stop_server(p, f):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    f.close()
    time.sleep(1)


def token_of(home):
    return (home / "session.token").read_text(encoding="utf-8").strip()


def req(port, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, headers=headers)
    with urllib.request.urlopen(r, timeout=180) as resp:
        return json.loads(resp.read().decode("utf-8", errors="replace"))


def cep(port, token, method, params=None):
    return req(port, "/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def task_wait(port, token, method, params):
    res = cep(port, token, method, params)
    if "error" in res:
        return res
    tid = res["result"]["task"]["task_id"]
    for _ in range(120):
        g = cep(port, token, "tasks.get", {"task_id": tid})["result"]
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.5)
    return cep(port, token, "tasks.result", {"task_id": tid})


def main():
    results = {}
    p, lf = start_server(HOME, PORT, OUT / "server_live134.log")
    try:
        tok = token_of(HOME)
        with urllib.request.urlopen(f"{BASE}/health", timeout=5) as r:
            results["health"] = {"status": r.status, "body": r.read().decode()}
        models = cep(PORT, tok, "models.list")
        res_m = models.get("result", [])
        results["models_count"] = len(res_m) if isinstance(res_m, list) else len(res_m.get("models", []))

        # Session + chat + context report + tool call
        s1 = cep(PORT, tok, "sessions.create", {"title": "r134-s1"})["result"]["id"]
        s2 = cep(PORT, tok, "sessions.create", {"title": "r134-s2"})["result"]["id"]
        c1 = req(PORT, "/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off", "return_prompt": True,
            "messages": [{"role": "user", "content": "Remember code word: MANGO. Reply OK."}],
        }, tok)
        c2 = req(PORT, "/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s2, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off", "return_prompt": True,
            "messages": [{"role": "user", "content": "Count from 1 to 3 in one short line."}],
        }, tok)
        results["chat_s1_ok"] = bool(c1["choices"][0]["message"].get("content"))
        results["chat_s2_ok"] = bool(c2["choices"][0]["message"].get("content"))
        results["context_s1"] = bool(c1.get("engine", {}).get("context"))
        results["context_s2"] = bool(c2.get("engine", {}).get("context"))

        # Tool call
        weather = {"type": "function", "function": {"name": "get_weather", "description": "Weather",
                   "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}
        tc = req(PORT, "/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "temperature": 0, "max_tokens": 128,
            "think_mode": "off", "tools": [weather],
            "messages": [{"role": "user", "content": "Weather in Paris? Use the tool."}],
        }, tok)
        results["tool_calls"] = len(tc["choices"][0]["message"].get("tool_calls") or [])

        # Notes CRUD + project + automation + activity
        n1 = cep(PORT, tok, "notes.create", {"text": "r134 live note 1", "scope": "global"})
        n2 = cep(PORT, tok, "notes.create", {"text": "r134 live note 2", "scope": "global"})
        results["notes_created"] = ("error" not in n1) and ("error" not in n2)
        if "result" in n2 and "id" in n2["result"]:
            cep(PORT, tok, "notes.delete", {"id": n2["result"]["id"]})
        results["notes_list_count"] = len(cep(PORT, tok, "notes.list").get("result", {}).get("notes", []))

        act = cep(PORT, tok, "activity.list", {"limit": 10})
        results["activity_ok"] = "result" in act

        # Storage copy files -> local-db (twice for idempotency), then switch_primary
        db = (HOME.parent / "live134.db").as_posix()
        st = cep(PORT, tok, "storage.set_store", {"kind": "sql", "name": "local-db", "url": "sqlite:" + db})
        results["set_store_ok"] = "error" not in st
        cp1 = task_wait(PORT, tok, "storage.copy", {"from": "files", "to": "local-db"})
        cp2 = task_wait(PORT, tok, "storage.copy", {"from": "files", "to": "local-db"})
        results["copy_1"] = cp1.get("result", cp1)
        results["copy_2_idempotent"] = cp2.get("result", cp2)
        sw = task_wait(PORT, tok, "storage.switch_primary", {"to": "local-db"})
        results["switch_primary"] = sw.get("result", sw)
    finally:
        stop_server(p, lf)

    # Restart server and verify persistence
    p2, lf2 = start_server(HOME, PORT, OUT / "server_live134_restart.log")
    try:
        tok2 = token_of(HOME)
        msgs = cep(PORT, tok2, "sessions.messages", {"session_id": s1})
        results["s1_msgs_after_restart"] = len(msgs.get("result", {}).get("messages", []))
        notes_after = cep(PORT, tok2, "notes.list")
        results["notes_after_restart"] = len(notes_after.get("result", {}).get("notes", []))
        n3 = cep(PORT, tok2, "notes.create", {"text": "r134 post-switch note", "scope": "global"})
        results["post_switch_note_ok"] = "error" not in n3
    finally:
        stop_server(p2, lf2)

    (OUT / "live_e2e_results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
