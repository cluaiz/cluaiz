import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

BIN = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve()
MODELS_4B = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def fresh_home(path: pathlib.Path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    os.symlink(MODELS_4B, path / "models")


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, log_path: pathlib.Path):
    env = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(home),
        "CLUAIZ_PORT": str(PORT),
    }
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(60):
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=1) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    raise RuntimeError(f"server did not become healthy; see {log_path}")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req(path: str, body=None, token=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=300) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        return {"http_error": e.code, "body": e.read().decode("utf-8", errors="replace")}


def cep(token: str, method: str, params=None):
    return req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def task_wait(token: str, method: str, params: dict):
    res = cep(token, method, params)
    if "error" in res or "http_error" in res:
        return res
    tid = res["result"]["task"]["task_id"]
    for _ in range(180):
        g = cep(token, "tasks.get", {"task_id": tid})["result"]
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.5)
    return cep(token, "tasks.result", {"task_id": tid})


def run_mongo_live():
    home = pathlib.Path.home() / "r136" / "home_mongo"
    fresh_home(home)
    out = {}
    p, lf = start_server(home, OUT / "mongo_live_1.log")
    try:
        tok = token_of(home)
        s1 = cep(tok, "sessions.create", {"title": "r136-mongo-live"})["result"]["id"]
        c1 = req("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M",
            "session_id": s1,
            "history": "engine",
            "temperature": 0,
            "max_tokens": 24,
            "think_mode": "off",
            "messages": [{"role": "user", "content": "Reply OK."}],
        }, tok)
        n1 = cep(tok, "notes.create", {"text": "r136 mongo live note", "scope": "global"})
        out["seed"] = {"session_id": s1, "chat_ok": "choices" in c1, "note_ok": "result" in n1}
        out["set_store"] = cep(tok, "storage.set_store", {
            "kind": "document",
            "name": "mongo",
            "url": "mongodb://127.0.0.1:37017/cluaiz_r136",
        })
        out["copy_files_to_mongo"] = task_wait(tok, "storage.copy", {"from": "files", "to": "mongo"})
        out["copy_mongo_to_files"] = task_wait(tok, "storage.copy", {"from": "mongo", "to": "files"})
        out["switch_primary_to_mongo"] = task_wait(tok, "storage.switch_primary", {"to": "mongo"})
    finally:
        stop_server(p, lf)

    p2, lf2 = start_server(home, OUT / "mongo_live_restart.log")
    try:
        tok2 = token_of(home)
        msgs = cep(tok2, "sessions.messages", {"session_id": s1})
        notes = cep(tok2, "notes.list")
        out["after_restart_msgs"] = len(msgs.get("result", {}).get("messages", []))
        out["after_restart_notes"] = len(notes.get("result", {}).get("notes", []))
    finally:
        stop_server(p2, lf2)

    (OUT / "mongo_live.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


def run_4b_tools():
    home = pathlib.Path.home() / "r136" / "home_4b_tools"
    fresh_home(home)
    out = {"calls": []}
    p, lf = start_server(home, OUT / "tools_4b_server.log")
    try:
        tok = token_of(home)
        proj = cep(tok, "projects.create", {"name": "R136 4B Tools"})
        p_info = proj.get("result", {})
        pid = p_info.get("id")
        p_dir = p_info.get("work_dir") or p_info.get("folder")
        if p_dir:
            cep(tok, "workspace.remember", {"path": p_dir, "name": "test-cmd", "fact": "Run cargo test -p cluaiz-agents.", "source": "r136"})
            cep(tok, "fs.write", {"path": f"{p_dir}/.agents/rules/style.md", "text": "---\ndescription: Style\ntrigger: model_decision\n---\nKeep functions short.\n"})

        s_id = cep(tok, "sessions.create", {"title": "r136-4b-tools"})["result"]["id"]
        prompts = [
            ("remember", "Call the remember tool with text: My favourite drink is masala chai."),
            ("recall", "Call the recall tool to search for masala chai."),
            ("open_memory", "Call the open_memory tool to open project memory fact test-cmd."),
            ("read_item", "Call the read_item tool with kind rule and name style."),
            ("task_update", "Call the task_update tool to add task: Verify 4B tools."),
            ("forget", "Call the forget tool to forget the note about masala chai."),
        ]
        for target, prompt in prompts:
            body = {
                "model": "qwen3-4b-gguf-Q4_K_M",
                "session_id": s_id,
                "project_id": pid,
                "history": "engine",
                "temperature": 0,
                "max_tokens": 192,
                "think_mode": "off",
                "messages": [{"role": "user", "content": prompt}],
            }
            resp = req("/v1/chat/completions", body, tok)
            out["calls"].append({"target_tool": target, "request": body, "response": resp})

        out["notes_after"] = cep(tok, "notes.list")
        out["session_messages"] = cep(tok, "sessions.messages", {"session_id": s_id})
    finally:
        stop_server(p, lf)

    (OUT / "tools_4b.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


if __name__ == "__main__":
    run_mongo_live()
    print("MONGO_LIVE_DONE")
    run_4b_tools()
    print("TOOLS_4B_DONE")
