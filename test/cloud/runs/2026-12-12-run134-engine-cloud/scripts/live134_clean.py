import json
import pathlib
import subprocess
import sys
import time
import urllib.request

HOME = pathlib.Path(sys.argv[1]).resolve()
BIN = pathlib.Path(sys.argv[2]).resolve()
OUT = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, port: int, log_path: pathlib.Path):
    env = {"PATH": "/usr/local/cuda/bin:/usr/bin:/bin", "HOME": str(pathlib.Path.home()), "CLUAIZ_HOME": str(home), "CLUAIZ_PORT": str(port)}
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(60):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=1) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    raise RuntimeError("server did not become healthy")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req(port: int, path: str, body=None, token=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    r = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, headers=headers)
    with urllib.request.urlopen(r, timeout=180) as resp:
        return json.loads(resp.read())


def cep(port: int, token: str, method: str, params=None):
    return req(port, "/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def task_wait(port: int, token: str, method: str, params: dict):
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
    p, lf = start_server(HOME, PORT, OUT / "server_clean1.log")
    try:
        tok = token_of(HOME)
        try:
            with urllib.request.urlopen(f"{BASE}/v1/cep", timeout=5) as r:
                results["cep_get_status"] = r.status
        except Exception as e:
            results["cep_get_status"] = str(e)

        s1 = cep(PORT, tok, "sessions.create", {"title": "clean-s1"})["result"]["id"]
        # Chat with session_id (Qwen 1.7B -> Qwen3.5 2B switch)
        c1 = req(PORT, "/v1/chat/completions", {
            "model": "qwen3-1.7b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off",
            "messages": [{"role": "user", "content": "Remember code word: PINEAPPLE. Reply OK."}],
        }, tok)
        c2 = req(PORT, "/v1/chat/completions", {
            "model": "qwen3.5-2b-mtp-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off",
            "messages": [{"role": "user", "content": "What code word did I ask you to remember?"}],
        }, tok)
        results["switch_qwen_1.7b_to_3.5_2b_reply"] = c2["choices"][0]["message"].get("content")
        results["switch_remembered_codeword"] = "PINEAPPLE" in (results["switch_qwen_1.7b_to_3.5_2b_reply"] or "").upper()

        # Notes CRUD
        n1 = cep(PORT, tok, "notes.create", {"text": "clean note 1", "scope": "global"})
        n2 = cep(PORT, tok, "notes.create", {"text": "clean note 2", "scope": "global"})
        del_res = None
        if "result" in n2 and "id" in n2["result"]:
            del_res = cep(PORT, tok, "notes.delete", {"id": n2["result"]["id"]})
        nl = cep(PORT, tok, "notes.list")
        results["notes_delete_res"] = del_res
        results["notes_list_after_delete"] = nl

        # Storage copy files -> local-db (twice) -> switch_primary -> copy back local-db -> files
        db = (HOME.parent / "clean134.db").as_posix()
        st = cep(PORT, tok, "storage.set_store", {"kind": "sql", "name": "local-db", "url": "sqlite:" + db})
        results["set_store_ok"] = "error" not in st
        cp1 = task_wait(PORT, tok, "storage.copy", {"from": "files", "to": "local-db"})
        cp2 = task_wait(PORT, tok, "storage.copy", {"from": "files", "to": "local-db"})
        results["copy_1"] = cp1.get("result", cp1)
        results["copy_2_idempotent"] = cp2.get("result", cp2)
        sw = task_wait(PORT, tok, "storage.switch_primary", {"to": "local-db"})
        results["switch_primary"] = sw.get("result", sw)
        cp_back = task_wait(PORT, tok, "storage.copy", {"from": "local-db", "to": "files"})
        results["copy_back_db_to_files"] = cp_back.get("result", cp_back)
    finally:
        stop_server(p, lf)

    # Restart and verify
    p2, lf2 = start_server(HOME, PORT, OUT / "server_clean2.log")
    try:
        tok2 = token_of(HOME)
        msgs = cep(PORT, tok2, "sessions.messages", {"session_id": s1})
        results["s1_msgs_after_restart"] = len(msgs.get("result", {}).get("messages", []))
        n3 = cep(PORT, tok2, "notes.create", {"text": "clean post-switch note", "scope": "global"})
        results["post_switch_note_ok"] = "error" not in n3
    finally:
        stop_server(p2, lf2)

    (OUT / "live_clean_results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
