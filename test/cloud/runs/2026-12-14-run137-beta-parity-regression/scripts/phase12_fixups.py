import concurrent.futures
import datetime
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
MODELS = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def fresh_home(path: pathlib.Path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    os.symlink(MODELS, path / "models")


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
    raise RuntimeError(f"server failed to start: {log_path}")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req(path: str, body=None, token=None, timeout=180):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        return {"http_error": e.code, "body": e.read().decode("utf-8", errors="replace")}


def cep(token: str, method: str, params=None, timeout=180):
    return req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token, timeout=timeout)


def task_wait(token: str, method: str, params: dict, polls=120):
    res = cep(token, method, params)
    if "error" in res or "http_error" in res:
        return res
    tid = res["result"]["task"]["task_id"]
    for _ in range(polls):
        g = cep(token, "tasks.get", {"task_id": tid})["result"]
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.5)
    return cep(token, "tasks.result", {"task_id": tid})


def test_replica_and_concurrency():
    home = pathlib.Path.home() / "r137" / "home_p1_rep2"
    fresh_home(home)
    out = {}
    subprocess.run(["sudo", "docker", "rm", "-f", "cluaiz-pg-rep"], capture_output=True)
    db_pass = os.environ["CLUAIZ_TEST_DB_PASS"]
    subprocess.run([
        "sudo", "docker", "run", "-d", "--name", "cluaiz-pg-rep", "-p", "15433:5432",
        "-e", f"POSTGRES_PASSWORD={db_pass}", "-e", "POSTGRES_DB=cluaiz_rep", "postgres:16"
    ], check=True)
    for _ in range(30):
        r = subprocess.run(["sudo", "docker", "exec", "cluaiz-pg-rep", "pg_isready", "-U", "postgres"], capture_output=True)
        if r.returncode == 0:
            break
        time.sleep(1)

    p, lf = start_server(home, OUT / "p1_rep2.log")
    try:
        tok = token_of(home)
        s1 = cep(tok, "sessions.create", {"title": "rep2-session"})["result"]["id"]
        n0 = cep(tok, "notes.create", {"text": "rep2 seed note", "scope": "global"})
        out["set_store"] = cep(tok, "storage.set_store", {
            "kind": "sql", "name": "pg_rep", "url": f"postgres://postgres:{db_pass}@127.0.0.1:15433/cluaiz_rep"
        })
        out["add_replica"] = task_wait(tok, "storage.add_replica", {"name": "pg_rep"})

        # 6 concurrent put_messages WITH id + role + content + 2 concurrent notes
        def w_msg(i: int):
            return cep(tok, "sessions.put_messages", {
                "session_id": s1,
                "messages": [{"id": f"m_conc_{i}", "role": "user", "content": f"conc_msg_{i}"}],
            })

        def w_note(i: int):
            return cep(tok, "notes.create", {"text": f"conc_note_{i}", "scope": "global"})

        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
            msg_futs = [ex.submit(w_msg, i) for i in range(6)]
            note_futs = [ex.submit(w_note, i) for i in range(2)]
            msg_res = [f.result() for f in msg_futs]
            note_res = [f.result() for f in note_futs]

        msgs_after_conc = cep(tok, "sessions.messages", {"session_id": s1}).get("result", {}).get("messages", [])
        notes_after_conc = cep(tok, "notes.list").get("result", {}).get("notes", [])
        out["concurrent"] = {
            "msg_errors": [r.get("error") for r in msg_res if "error" in r],
            "note_errors": [r.get("error") for r in note_res if "error" in r],
            "msg_count": len(msgs_after_conc),
            "msg_contents": sorted(str(m.get("content")) for m in msgs_after_conc),
            "notes_count": len(notes_after_conc),
        }

        # Stop replica DB, write message + note + chat, verify primary succeeds & outbox queues
        subprocess.run(["sudo", "docker", "stop", "cluaiz-pg-rep"], check=True)
        put_down = cep(tok, "sessions.put_messages", {
            "session_id": s1,
            "messages": [{"id": "m_rep_down", "role": "user", "content": "msg_while_rep_down"}],
        })
        note_down = cep(tok, "notes.create", {"text": "note_while_rep_down", "scope": "global"})
        chat_down = req("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "temperature": 0, "max_tokens": 12, "think_mode": "off",
            "messages": [{"role": "user", "content": "Say REP_DOWN_OK."}],
        }, tok)
        sync_down = task_wait(tok, "storage.sync_now", {"name": "pg_rep"})
        status_down = cep(tok, "storage.status")

        # Recover replica DB, replay outbox twice (idempotency check)
        subprocess.run(["sudo", "docker", "start", "cluaiz-pg-rep"], check=True)
        for _ in range(30):
            r = subprocess.run(["sudo", "docker", "exec", "cluaiz-pg-rep", "pg_isready", "-U", "postgres"], capture_output=True)
            if r.returncode == 0:
                break
            time.sleep(1)

        sync_rec_1 = task_wait(tok, "storage.sync_now", {"name": "pg_rep"})
        time.sleep(1.5)
        status_rec_1 = cep(tok, "storage.status")
        sync_rec_2 = task_wait(tok, "storage.sync_now", {"name": "pg_rep"})
        status_rec_2 = cep(tok, "storage.status")

        # Count rows in Postgres replica directly
        pg_tables = subprocess.run([
            "sudo", "docker", "exec", "cluaiz-pg-rep", "psql", "-U", "postgres", "-d", "cluaiz_rep",
            "-t", "-A", "-c",
            "SELECT table_name FROM information_schema.tables WHERE table_schema='public' ORDER BY table_name;"
        ], capture_output=True, text=True)
        pg_counts = subprocess.run([
            "sudo", "docker", "exec", "cluaiz-pg-rep", "psql", "-U", "postgres", "-d", "cluaiz_rep",
            "-t", "-A", "-c",
            "SELECT (SELECT count(*) FROM sessions) AS sessions_cnt, (SELECT count(*) FROM records WHERE kind='note') AS notes_cnt;"
        ], capture_output=True, text=True)

        out["outbox_recovery"] = {
            "put_down_ok": "result" in put_down,
            "put_down": put_down,
            "note_down_ok": "result" in note_down,
            "chat_down_ok": "choices" in chat_down,
            "sync_while_down": sync_down,
            "status_while_down": status_down.get("result", {}).get("replicas"),
            "sync_rec_1": sync_rec_1,
            "status_after_rec_1": status_rec_1.get("result", {}).get("replicas"),
            "sync_rec_2": sync_rec_2,
            "status_after_rec_2": status_rec_2.get("result", {}).get("replicas"),
            "pg_tables": pg_tables.stdout.strip().splitlines(),
            "pg_counts_raw": pg_counts.stdout.strip(),
            "pg_counts_err": pg_counts.stderr.strip(),
        }
    finally:
        stop_server(p, lf)
        subprocess.run(["sudo", "docker", "rm", "-f", "cluaiz-pg-rep"], capture_output=True)

    (OUT / "p1_rep2_concurrency.json").write_text(json.dumps(out, indent=2), encoding="utf-8")


def test_auto_db_roundtrip_with_workspace_set(backend_name: str, kind: str, url: str):
    home = pathlib.Path.home() / "r137" / f"home_auto_diag_{backend_name}"
    fresh_home(home)
    out = {"backend": backend_name}
    p1, l1 = start_server(home, OUT / f"auto_diag_{backend_name}_1.log")
    try:
        tok = token_of(home)
        proj = cep(tok, "projects.create", {"name": f"Diag_{backend_name}"})
        pdir = proj["result"]["work_dir"]
        out["pdir"] = pdir
        cep(tok, "workspace.set", {"path": pdir})
        yaml_txt = "automation: cluaiz.automation/1\nname: diag_auto\non:\n  - manual: {}\nsteps:\n  - id: s1\n    set:\n      ok: 1\n"
        out["save"] = cep(tok, "automations.save", {"text": yaml_txt, "format": "yaml"})
        out["run_1"] = task_wait(tok, "automations.run", {"name": "diag_auto"})
        out["before_list"] = cep(tok, "automations.list").get("result", {}).get("automations", [])
        cep(tok, "storage.set_store", {"kind": kind, "name": backend_name, "url": url})
        out["copy_to_db"] = task_wait(tok, "storage.copy", {"from": "files", "to": backend_name})
        out["switch_to_db"] = task_wait(tok, "storage.switch_primary", {"to": backend_name})
    finally:
        stop_server(p1, l1)

    # Restart on DB primary
    p2, l2 = start_server(home, OUT / f"auto_diag_{backend_name}_2.log")
    try:
        tok2 = token_of(home)
        out["db_list_before_ws_set"] = cep(tok2, "automations.list").get("result", {}).get("automations", [])
        ws2 = cep(tok2, "workspace.set", {"path": pdir})
        out["db_ws_set_ok"] = "result" in ws2
        out["db_list_after_ws_set"] = cep(tok2, "automations.list").get("result", {}).get("automations", [])
        out["db_run_after_ws_set"] = task_wait(tok2, "automations.run", {"name": "diag_auto"})
        out["db_runs_list"] = len(cep(tok2, "automations.runs", {"name": "diag_auto"}).get("result", {}).get("runs", []))
        out["copy_back"] = task_wait(tok2, "storage.copy", {"from": backend_name, "to": "files"})
        out["switch_back"] = task_wait(tok2, "storage.switch_primary", {"to": "files"})
    finally:
        stop_server(p2, l2)

    # Restart on Files primary
    p3, l3 = start_server(home, OUT / f"auto_diag_{backend_name}_3.log")
    try:
        tok3 = token_of(home)
        out["files_list_before_ws_set"] = cep(tok3, "automations.list").get("result", {}).get("automations", [])
        cep(tok3, "workspace.set", {"path": pdir})
        out["files_list_after_ws_set"] = cep(tok3, "automations.list").get("result", {}).get("automations", [])
        out["files_runs_list"] = len(cep(tok3, "automations.runs", {"name": "diag_auto"}).get("result", {}).get("runs", []))
    finally:
        stop_server(p3, l3)

    return out


def test_phase2_fixups():
    home = pathlib.Path.home() / "r137" / "home_p2_fix"
    fresh_home(home)
    out = {}
    p1, l1 = start_server(home, OUT / "p2_fix_1.log")
    try:
        tok = token_of(home)
        s1 = cep(tok, "sessions.create", {"title": "p2-fix-s1"})["result"]["id"]
        proj = cep(tok, "projects.create", {"name": "P2 Fixup Proj"})
        pid = proj["result"]["id"]
        pdir = proj["result"]["work_dir"]
        prev = proj["result"]["revision"]
        cep(tok, "workspace.set", {"path": pdir})

        # 1. Embeddings document put / search / retract
        cep(tok, "fs.write", {"path": f"{pdir}/doc.txt", "text": "hello inside workspace"})
        emb_put = cep(tok, "embeddings.put_document", {
            "session_id": s1, "ref": "doc-1",
            "text": "Cluaiz parity supports SQLite PostgreSQL MySQL and MongoDB.",
        })
        emb_search = cep(tok, "embeddings.search", {"query": "PostgreSQL parity"})
        emb_ret = cep(tok, "embeddings.retract_document", {"session_id": s1, "ref": "doc-1"})
        out["embeddings"] = {
            "put": emb_put,
            "search": emb_search,
            "retract": emb_ret,
        }

        # 2. Automation save, validate, get, explain, disable/enable, rename-while-running, rerun_from, cancel
        slow_yaml = (
            "automation: cluaiz.automation/1\n"
            "name: p2_slow\n"
            "on:\n"
            "  - manual: {}\n"
            "steps:\n"
            "  - id: s1\n"
            "    set:\n"
            "      x: 1\n"
            "  - id: wait_step\n"
            "    wait:\n"
            "      for: 4s\n"
        )
        a_val = cep(tok, "automations.validate", {"text": slow_yaml, "format": "yaml"})
        a_save = cep(tok, "automations.save", {"text": slow_yaml, "format": "yaml", "permissions_confirmed": True})
        a_get = cep(tok, "automations.get", {"name": "p2_slow"})
        a_exp = cep(tok, "automations.explain", {"name": "p2_slow"})
        a_dis = cep(tok, "automations.disable", {"name": "p2_slow"})
        a_en = cep(tok, "automations.enable", {"name": "p2_slow"})

        run1 = cep(tok, "automations.run", {"name": "p2_slow"})
        time.sleep(0.6)
        ren_mid = cep(tok, "projects.update", {"id": pid, "revision": prev, "name": "P2 Fixup Renamed"})
        tid1 = run1.get("result", {}).get("task", {}).get("task_id")
        run_id = run1.get("result", {}).get("run_id")
        if tid1:
            for _ in range(60):
                g = cep(tok, "tasks.get", {"task_id": tid1})["result"]
                if g.get("status") not in ("working", "submitted"):
                    break
                time.sleep(0.5)
        run1_res = cep(tok, "tasks.result", {"task_id": tid1}) if tid1 else {}
        a_runs = cep(tok, "automations.runs", {"name": "p2_slow"})
        a_rget = cep(tok, "automations.run_get", {"run_id": run_id}) if run_id else {}
        a_rerun = task_wait(tok, "automations.rerun_from", {"run_id": run_id, "from": "s1"}) if run_id else {}

        # Run 2 & cancel while waiting
        run2 = cep(tok, "automations.run", {"name": "p2_slow"})
        time.sleep(0.5)
        tid2 = run2.get("result", {}).get("task", {}).get("task_id")
        cancel_res = cep(tok, "tasks.cancel", {"task_id": tid2}) if tid2 else {}
        time.sleep(1.0)
        cancel_task = cep(tok, "tasks.get", {"task_id": tid2}) if tid2 else {}

        out["automations"] = {
            "validate_valid": a_val.get("result", {}).get("valid"),
            "save_ok": "result" in a_save,
            "save": a_save,
            "get_ok": "result" in a_get,
            "explain_ok": "result" in a_exp,
            "disable_ok": "result" in a_dis and not a_dis["result"].get("enabled", True),
            "enable_ok": "result" in a_en and a_en["result"].get("enabled", False),
            "run1_start_ok": "result" in run1,
            "rename_while_running": ren_mid,
            "run1_result": run1_res,
            "runs_count": len(a_runs.get("result", {}).get("runs", [])),
            "run_get_status": a_rget.get("result", {}).get("status"),
            "rerun_from_res": a_rerun,
            "cancel_res": cancel_res,
            "cancel_task": cancel_task,
        }

        # 3. tools.discover + activity.day + activity.month + usage.get
        today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
        t_disc = cep(tok, "tools.discover", {"query": "read notes.txt from my project", "explain": True})
        act_day = cep(tok, "activity.day", {"date": today})
        act_mon = cep(tok, "activity.month", {"month": today[:7]})
        usg = cep(tok, "usage.get", {"from": today, "to": today})
        out["tools_activity"] = {
            "tools_discover": t_disc,
            "activity_day_ok": "result" in act_day,
            "activity_day_lines": len(act_day.get("result", {}).get("lines", [])),
            "activity_month_ok": "result" in act_mon,
            "usage_get": usg,
        }

        # 4. Scoped token fs.read /etc/passwd refusal check
        t_cre = cep(tok, "tokens.create", {"name": "scoped_p2", "scopes": ["read"]})
        sc_tok = t_cre.get("result", {}).get("key") or t_cre.get("result", {}).get("token")
        fs_in = cep(sc_tok, "fs.read", {"path": f"{pdir}/doc.txt"}) if sc_tok else None
        fs_etc = cep(sc_tok, "fs.read", {"path": "/etc/passwd"}) if sc_tok else None
        t_rev = cep(tok, "tokens.revoke", {"token": "scoped_p2"})
        out["scoped_fs"] = {
            "token_created": sc_tok is not None,
            "token_create_keys": list(t_cre.get("result", {}).keys()),
            "fs_in_workspace": fs_in,
            "fs_etc_passwd": fs_etc,
            "revoke_ok": "result" in t_rev,
        }
    finally:
        stop_server(p1, l1)

    # Restart and verify p2_slow + runs survive with workspace.set
    p2, l2 = start_server(home, OUT / "p2_fix_2.log")
    try:
        tok2 = token_of(home)
        projs2 = cep(tok2, "projects.list").get("result", {}).get("projects", [])
        pdir2 = projs2[0]["work_dir"]
        cep(tok2, "workspace.set", {"path": pdir2})
        list2 = cep(tok2, "automations.list").get("result", {}).get("automations", [])
        runs2 = cep(tok2, "automations.runs", {"name": "p2_slow"}).get("result", {}).get("runs", [])
        out["after_restart"] = {
            "project_name": projs2[0]["name"],
            "automations_count": len(list2),
            "runs_count": len(runs2),
        }
    finally:
        stop_server(p2, l2)

    (OUT / "p2_fixups.json").write_text(json.dumps(out, indent=2), encoding="utf-8")


def main():
    db_pass = os.environ["CLUAIZ_TEST_DB_PASS"]
    test_replica_and_concurrency()
    diag = [
        test_auto_db_roundtrip_with_workspace_set("sqlite", "sqlite", ""),
        test_auto_db_roundtrip_with_workspace_set("postgres", "sql", f"postgres://postgres:{db_pass}@127.0.0.1:15432/cluaiz_test"),
    ]
    (OUT / "p1_auto_diag.json").write_text(json.dumps(diag, indent=2), encoding="utf-8")
    test_phase2_fixups()
    print("PHASE12_FIXUPS_COMPLETE")


if __name__ == "__main__":
    main()
