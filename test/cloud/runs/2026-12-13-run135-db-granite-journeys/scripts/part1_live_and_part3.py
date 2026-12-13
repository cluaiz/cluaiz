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
MODELS_SRC = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def fresh_home(path: pathlib.Path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    os.symlink(MODELS_SRC, path / "models")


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
        with urllib.request.urlopen(r, timeout=240) as resp:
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


def run_part1_live_dbs():
    home = pathlib.Path.home() / "r135" / "home_live_db"
    fresh_home(home)
    out = {"databases": {}}
    p, lf = start_server(home, OUT / "part1_live_db_1.log")
    try:
        tok = token_of(home)
        s1 = cep(tok, "sessions.create", {"title": "r135-db-live"})["result"]["id"]
        c1 = req("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M",
            "session_id": s1,
            "history": "engine",
            "temperature": 0,
            "max_tokens": 24,
            "think_mode": "off",
            "messages": [{"role": "user", "content": "Reply OK."}],
        }, tok)
        n1 = cep(tok, "notes.create", {"text": "r135 live db seed note", "scope": "global"})
        out["seed"] = {"session_id": s1, "chat_ok": "choices" in c1, "note_ok": "result" in n1}
    finally:
        stop_server(p, lf)

    dbs = [
        ("postgres", "sql", "postgres://postgres:cluaizpass@127.0.0.1:15432/cluaiz_live"),
        ("mysql", "sql", "mysql://root:cluaizpass@127.0.0.1:13306/cluaiz_live"),
        ("mongodb", "mongodb", "mongodb://127.0.0.1:37017/cluaiz_live"),
    ]
    for name, kind, url in dbs:
        rec = {}
        p, lf = start_server(home, OUT / f"part1_live_{name}_a.log")
        try:
            tok = token_of(home)
            rec["set_store"] = cep(tok, "storage.set_store", {"kind": kind, "name": name, "url": url})
            rec["copy_files_to_db"] = task_wait(tok, "storage.copy", {"from": "files", "to": name})
            rec["copy_db_to_files"] = task_wait(tok, "storage.copy", {"from": name, "to": "files"})
            rec["switch_primary_to_db"] = task_wait(tok, "storage.switch_primary", {"to": name})
        finally:
            stop_server(p, lf)

        p2, lf2 = start_server(home, OUT / f"part1_live_{name}_restart.log")
        try:
            tok2 = token_of(home)
            msgs = cep(tok2, "sessions.messages", {"session_id": s1})
            notes = cep(tok2, "notes.list")
            rec["after_restart_msgs"] = len(msgs.get("result", {}).get("messages", []))
            rec["after_restart_notes"] = len(notes.get("result", {}).get("notes", []))
            rec["switch_back_to_files"] = task_wait(tok2, "storage.switch_primary", {"to": "files"})
        finally:
            stop_server(p2, lf2)
        out["databases"][name] = rec

    (OUT / "part1_live_dbs.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


def run_part3_journeys():
    home = pathlib.Path.home() / "r135" / "home_journeys"
    fresh_home(home)
    out = {"tools_journey": [], "memory_journey": {}, "workspace_journey": {}}

    p, lf = start_server(home, OUT / "part3_server_1.log")
    try:
        tok = token_of(home)
        # Create project for workspace + tools
        proj = cep(tok, "projects.create", {"name": "Beta Journey Alpha"})
        out["workspace_journey"]["create"] = proj
        p_info = proj.get("result", {})
        pid = p_info.get("id")
        p_dir = p_info.get("work_dir") or p_info.get("folder")
        p_rev = p_info.get("revision")

        # Write a file + project memory fact + rule so built-in tools have targets
        if p_dir:
            out["workspace_journey"]["fs_write"] = cep(tok, "fs.write", {"path": f"{p_dir}/hello.txt", "text": "hello beta 135\n"})
            out["workspace_journey"]["workspace_remember"] = cep(tok, "workspace.remember", {
                "path": p_dir, "name": "build-tool", "fact": "Use cargo build -p cmd --release.", "source": "run135"
            })
            out["workspace_journey"]["fs_write_rule"] = cep(tok, "fs.write", {
                "path": f"{p_dir}/.agents/rules/style.md",
                "text": "---\ndescription: Style rule\ntrigger: model_decision\n---\nKeep functions short.\n"
            })

        # Memory journey: notes create -> update (replaces) -> delete (invalidate)
        n_create = cep(tok, "notes.create", {"text": "Beta user likes concise answers.", "scope": "global", "kind": "preference"})
        out["memory_journey"]["notes_create"] = n_create
        n1_id = n_create.get("result", {}).get("note", {}).get("id")
        if n1_id:
            n_update = cep(tok, "notes.create", {"text": "Beta user likes very concise Hinglish answers.", "scope": "global", "replaces": n1_id})
            out["memory_journey"]["notes_update"] = n_update
            n2_id = n_update.get("result", {}).get("note", {}).get("id")
            if n2_id:
                n_temp = cep(tok, "notes.create", {"text": "Temporary note to delete.", "scope": "global"})
                out["memory_journey"]["notes_create_temp"] = n_temp
                nt_id = n_temp.get("result", {}).get("note", {}).get("id")
                if nt_id:
                    out["memory_journey"]["notes_delete"] = cep(tok, "notes.invalidate", {"id": nt_id})

        # Built-in tools journey via chat with qwen3.5-2b-mtp-gguf-Q4_K_M
        s_tools = cep(tok, "sessions.create", {"title": "r135-builtin-tools"})["result"]["id"]
        tool_prompts = [
            ("remember", "Use the remember tool right now to save this preference: My favourite colour is cobalt blue."),
            ("recall", "Use the recall tool right now to search for favourite colour."),
            ("open_memory", "Use the open_memory tool right now to open project memory."),
            ("read_item", "Use the read_item tool right now to read rule style."),
            ("task_update", "Use the task_update tool right now to add a task: Check beta tools."),
            ("forget", "Use the forget tool right now to forget the note about cobalt blue if you know its id, otherwise check notes."),
        ]
        for tname, prompt in tool_prompts:
            req_body = {
                "model": "qwen3.5-2b-mtp-gguf-Q4_K_M",
                "session_id": s_tools,
                "project_id": pid,
                "history": "engine",
                "temperature": 0,
                "max_tokens": 192,
                "think_mode": "off",
                "messages": [{"role": "user", "content": prompt}],
            }
            resp = req("/v1/chat/completions", req_body, tok)
            out["tools_journey"].append({
                "target_tool": tname,
                "request": req_body,
                "response": resp,
            })

        # Workspace rename
        if pid and p_rev is not None:
            ren = cep(tok, "projects.update", {"id": pid, "revision": p_rev, "name": "Beta Journey Renamed"})
            out["workspace_journey"]["rename"] = ren
            new_dir = ren.get("result", {}).get("work_dir") or ren.get("result", {}).get("folder")
            if new_dir:
                out["workspace_journey"]["fs_list_after_rename"] = cep(tok, "fs.list", {"path": new_dir, "recursive": False})
                out["workspace_journey"]["workspace_memory_after_rename"] = cep(tok, "workspace.memory", {"path": new_dir})
    finally:
        stop_server(p, lf)

    # Restart server and read back notes + project memory
    p2, lf2 = start_server(home, OUT / "part3_server_restart.log")
    try:
        tok2 = token_of(home)
        out["memory_journey"]["notes_list_after_restart"] = cep(tok2, "notes.list")
        out["workspace_journey"]["projects_list_after_restart"] = cep(tok2, "projects.list")
        projs = out["workspace_journey"]["projects_list_after_restart"].get("result", {}).get("projects", [])
        if projs:
            wdir = projs[0].get("work_dir") or projs[0].get("folder")
            if wdir:
                out["memory_journey"]["workspace_memory_after_restart"] = cep(tok2, "workspace.memory", {"path": wdir})
    finally:
        stop_server(p2, lf2)

    (OUT / "part3_journeys.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


if __name__ == "__main__":
    p1 = run_part1_live_dbs()
    print("PART1_LIVE_DBS_DONE")
    p3 = run_part3_journeys()
    print("PART3_JOURNEYS_DONE")
