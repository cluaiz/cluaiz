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
DB_PASS = os.environ["CLUAIZ_TEST_DB_PASS"]
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def fresh_home(path: pathlib.Path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    if MODELS.exists():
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
    raise RuntimeError(f"server failed: {log_path}")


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
        time.sleep(0.3)
    return cep(token, "tasks.result", {"task_id": tid})


def wait_run_task(token: str, run_start_res: dict):
    tid = run_start_res["result"]["task"]["task_id"]
    for _ in range(120):
        g = cep(token, "tasks.get", {"task_id": tid})["result"]
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.3)
    return cep(token, "tasks.result", {"task_id": tid})


def test_rerun_from_both_modes():
    home = pathlib.Path.home() / "r139" / "home_rerun"
    fresh_home(home)
    out = {}
    p1, l1 = start_server(home, OUT / "live_rerun_1.log")
    try:
        tok = token_of(home)
        proj = cep(tok, "projects.create", {"name": "Rerun Two Step Proj"})["result"]
        pid, pdir, prev = proj["id"], proj["work_dir"], proj["revision"]
        cep(tok, "workspace.set", {"path": pdir})

        # Two-step automation: s1 has side effect (creates note) + output; wait_step sleeps 3s
        yaml_txt = (
            "automation: cluaiz.automation/1\n"
            "name: p2_slow\n"
            "on:\n"
            "  - manual: {}\n"
            "permissions:\n"
            "  methods:\n"
            "    - notes.create\n"
            "  scopes:\n"
            "    - write\n"
            "steps:\n"
            "  - id: s1\n"
            "    call: notes.create\n"
            "    with:\n"
            "      text: s1_note_side_effect\n"
            "      scope: global\n"
            "  - id: wait_step\n"
            "    wait:\n"
            "      for: 3s\n"
        )
        out["validate"] = cep(tok, "automations.validate", {"text": yaml_txt, "format": "yaml"})
        out["save"] = cep(tok, "automations.save", {"text": yaml_txt, "format": "yaml", "permissions_confirmed": True})

        # Enable/disable using result.automation.enabled + automations.get verification
        dis = cep(tok, "automations.disable", {"name": "p2_slow"})
        dis_get = cep(tok, "automations.get", {"name": "p2_slow"})
        en = cep(tok, "automations.enable", {"name": "p2_slow"})
        en_get = cep(tok, "automations.get", {"name": "p2_slow"})
        out["enable_disable"] = {
            "disable_reply_enabled": dis.get("result", {}).get("automation", {}).get("enabled"),
            "disable_get_enabled": dis_get.get("result", {}).get("automation", {}).get("enabled"),
            "enable_reply_enabled": en.get("result", {}).get("automation", {}).get("enabled"),
            "enable_get_enabled": en_get.get("result", {}).get("automation", {}).get("enabled"),
        }

        # A. WITHOUT project rename
        r_plain = task_wait(tok, "automations.run", {"name": "p2_slow"})
        r_plain_id = r_plain.get("result", {}).get("run_id")
        notes_after_r_plain = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_plain = cep(tok, "automations.run_get", {"run_id": r_plain_id}) if r_plain_id else {}

        # Rerun from wait_step -> s1 must be reused, NO duplicate note!
        rr_plain_wait = task_wait(tok, "automations.rerun_from", {"run_id": r_plain_id, "from": "wait_step"})
        rr_plain_wait_id = rr_plain_wait.get("result", {}).get("run_id")
        notes_after_rr_wait = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_plain_wait = cep(tok, "automations.run_get", {"run_id": rr_plain_wait_id}) if rr_plain_wait_id else {}

        # Rerun from s1 -> s1 runs again, creates 2nd note!
        rr_plain_s1 = task_wait(tok, "automations.rerun_from", {"run_id": r_plain_id, "from": "s1"})
        rr_plain_s1_id = rr_plain_s1.get("result", {}).get("run_id")
        notes_after_rr_s1 = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_plain_s1 = cep(tok, "automations.run_get", {"run_id": rr_plain_s1_id}) if rr_plain_s1_id else {}

        out["without_rename"] = {
            "initial_run": r_plain.get("result"),
            "initial_steps": rg_plain.get("result", {}).get("steps"),
            "notes_after_initial": notes_after_r_plain,
            "rerun_wait_step": rr_plain_wait.get("result") or rr_plain_wait.get("error"),
            "rerun_wait_steps": rg_plain_wait.get("result", {}).get("steps"),
            "notes_after_rerun_wait_step": notes_after_rr_wait,
            "rerun_s1": rr_plain_s1.get("result") or rr_plain_s1.get("error"),
            "rerun_s1_steps": rg_plain_s1.get("result", {}).get("steps"),
            "notes_after_rerun_s1": notes_after_rr_s1,
        }

        # B. WITH mid-run project rename
        start_ren = cep(tok, "automations.run", {"name": "p2_slow"})
        time.sleep(0.8)
        ren_res = cep(tok, "projects.update", {"id": pid, "revision": prev, "name": "Rerun Two Step Renamed"})
        new_pdir = ren_res["result"]["work_dir"]
        r_ren = wait_run_task(tok, start_ren)
        r_ren_id = r_ren.get("result", {}).get("run_id")
        notes_after_ren_run = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_ren = cep(tok, "automations.run_get", {"run_id": r_ren_id}) if r_ren_id else {}

        # Rerun from wait_step after rename -> no duplicate note
        rr_ren_wait = task_wait(tok, "automations.rerun_from", {"run_id": r_ren_id, "from": "wait_step"})
        rr_ren_wait_id = rr_ren_wait.get("result", {}).get("run_id")
        notes_after_ren_rr_wait = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_ren_wait = cep(tok, "automations.run_get", {"run_id": rr_ren_wait_id}) if rr_ren_wait_id else {}

        # Rerun from s1 after rename -> new note created
        rr_ren_s1 = task_wait(tok, "automations.rerun_from", {"run_id": r_ren_id, "from": "s1"})
        rr_ren_s1_id = rr_ren_s1.get("result", {}).get("run_id")
        notes_after_ren_rr_s1 = len(cep(tok, "notes.list").get("result", {}).get("notes", []))
        rg_ren_s1 = cep(tok, "automations.run_get", {"run_id": rr_ren_s1_id}) if rr_ren_s1_id else {}

        out["with_midrun_rename"] = {
            "rename_res": ren_res.get("result"),
            "run_res": r_ren.get("result"),
            "run_steps": rg_ren.get("result", {}).get("steps"),
            "notes_after_run": notes_after_ren_run,
            "rerun_wait_step": rr_ren_wait.get("result") or rr_ren_wait.get("error"),
            "rerun_wait_steps": rg_ren_wait.get("result", {}).get("steps"),
            "notes_after_rerun_wait_step": notes_after_ren_rr_wait,
            "rerun_s1": rr_ren_s1.get("result") or rr_ren_s1.get("error"),
            "rerun_s1_steps": rg_ren_s1.get("result", {}).get("steps"),
            "notes_after_rerun_s1": notes_after_ren_rr_s1,
        }
    finally:
        stop_server(p1, l1)

    # Restart server, re-select renamed project, verify persistence + rerun after restart
    p2, l2 = start_server(home, OUT / "live_rerun_2.log")
    try:
        tok2 = token_of(home)
        cep(tok2, "workspace.set", {"path": new_pdir})
        list_after = cep(tok2, "automations.list").get("result", {}).get("automations", [])
        get_after = cep(tok2, "automations.get", {"name": "p2_slow"}).get("result", {})
        runs_after = cep(tok2, "automations.runs", {"name": "p2_slow"}).get("result", {}).get("runs", [])
        out["after_restart"] = {
            "automations_count": len(list_after),
            "enabled": get_after.get("automation", {}).get("enabled"),
            "runs_count": len(runs_after),
        }
    finally:
        stop_server(p2, l2)

    # Check server logs for reserved field warnings (e.g. dropping id/kind)
    log_txt = (OUT / "live_rerun_1.log").read_text(errors="replace") + (OUT / "live_rerun_2.log").read_text(errors="replace")
    warn_lines = [ln for ln in log_txt.splitlines() if "WARN" in ln or "reserved" in ln.lower() or "discarded" in ln.lower()]
    out["server_warnings"] = warn_lines
    return out


def test_store_restore_and_enable_disable(name: str, kind: str, url: str, database: str = None):
    home = pathlib.Path.home() / "r139" / f"home_store_{name}"
    fresh_home(home)
    out = {"backend": name, "kind": kind}

    p1, l1 = start_server(home, OUT / f"live_store_{name}_1.log")
    try:
        tok = token_of(home)
        out["initial_status"] = cep(tok, "storage.status").get("result")
        proj = cep(tok, "projects.create", {"name": f"Restore {name}"})["result"]
        pdir = proj["work_dir"]
        cep(tok, "workspace.set", {"path": pdir})
        cep(tok, "workspace.remember", {"path": pdir, "name": "backend-fact", "fact": f"Fact for {name}", "source": "r139"})
        auto_y = f"automation: cluaiz.automation/1\nname: auto_{name}\non:\n  - manual: {{}}\nsteps:\n  - id: s1\n    set:\n      backend: {name}\n"
        cep(tok, "automations.save", {"text": auto_y, "format": "yaml", "permissions_confirmed": True})
        cep(tok, "notes.create", {"text": f"note_{name}", "scope": "global"})
        out["seed_run"] = task_wait(tok, "automations.run", {"name": f"auto_{name}"}).get("result")

        # Disable & check automations.get, then enable & check automations.get
        dis = cep(tok, "automations.disable", {"name": f"auto_{name}"})
        dis_get = cep(tok, "automations.get", {"name": f"auto_{name}"})
        en = cep(tok, "automations.enable", {"name": f"auto_{name}"})
        en_get = cep(tok, "automations.get", {"name": f"auto_{name}"})
        out["toggle"] = {
            "dis_reply": dis.get("result", {}).get("automation", {}).get("enabled"),
            "dis_get": dis_get.get("result", {}).get("automation", {}).get("enabled"),
            "en_reply": en.get("result", {}).get("automation", {}).get("enabled"),
            "en_get": en_get.get("result", {}).get("automation", {}).get("enabled"),
        }

        spec = {"kind": kind, "name": name, "url": url}
        if database:
            spec["database"] = database
        out["set_store"] = cep(tok, "storage.set_store", spec).get("result")
        out["test_store"] = cep(tok, "storage.test_store", {"name": name}).get("result")
        out["copy_to_db"] = task_wait(tok, "storage.copy", {"from": "files", "to": name}).get("result")
        out["switch_to_db"] = task_wait(tok, "storage.switch_primary", {"to": name}).get("result")
        out["status_after_switch"] = cep(tok, "storage.status").get("result")
    finally:
        stop_server(p1, l1)

    # Restart on DB primary & re-select project workspace
    p2, l2 = start_server(home, OUT / f"live_store_{name}_db.log")
    try:
        tok2 = token_of(home)
        status_db = cep(tok2, "storage.status").get("result")
        ws_db = cep(tok2, "workspace.set", {"path": pdir})
        list_db = cep(tok2, "automations.list").get("result", {}).get("automations", [])
        get_db = cep(tok2, "automations.get", {"name": f"auto_{name}"}).get("result", {})
        run_db = task_wait(tok2, "automations.run", {"name": f"auto_{name}"}).get("result")
        mem_db = cep(tok2, "workspace.memory", {"path": pdir}).get("result", {}).get("facts", [])
        out["on_db_after_restart"] = {
            "status_primary": status_db.get("default", {}).get("primary") or status_db.get("resolved", {}).get("primary") or status_db,
            "workspace_set_ok": "result" in ws_db,
            "automations_count": len(list_db),
            "get_enabled": get_db.get("automation", {}).get("enabled"),
            "run_status": run_db.get("status") if run_db else None,
            "project_memory_count": len(mem_db),
        }
        out["copy_to_files"] = task_wait(tok2, "storage.copy", {"from": name, "to": "files"}).get("result")
        out["switch_to_files"] = task_wait(tok2, "storage.switch_primary", {"to": "files"}).get("result")
    finally:
        stop_server(p2, l2)

    # Restart on Files primary & re-select project workspace
    p3, l3 = start_server(home, OUT / f"live_store_{name}_files.log")
    try:
        tok3 = token_of(home)
        status_f = cep(tok3, "storage.status").get("result")
        ws_f = cep(tok3, "workspace.set", {"path": pdir})
        list_f = cep(tok3, "automations.list").get("result", {}).get("automations", [])
        get_f = cep(tok3, "automations.get", {"name": f"auto_{name}"}).get("result", {})
        runs_f = cep(tok3, "automations.runs", {"name": f"auto_{name}"}).get("result", {}).get("runs", [])
        out["on_files_after_restart"] = {
            "status": status_f,
            "workspace_set_ok": "result" in ws_f,
            "automations_count": len(list_f),
            "get_enabled": get_f.get("automation", {}).get("enabled"),
            "runs_count": len(runs_f),
        }
    finally:
        stop_server(p3, l3)
    return out


def test_replica_outbox_empty_params():
    home = pathlib.Path.home() / "r139" / "home_replica"
    fresh_home(home)
    out = {}
    subprocess.run(["sudo", "docker", "rm", "-f", "cluaiz-pg-rep"], capture_output=True)
    subprocess.run([
        "sudo", "docker", "run", "-d", "--name", "cluaiz-pg-rep", "-p", "15433:5432",
        "-e", f"POSTGRES_PASSWORD={DB_PASS}", "-e", "POSTGRES_DB=cluaiz_rep", "postgres:16"
    ], check=True)
    for _ in range(30):
        if subprocess.run(["sudo", "docker", "exec", "cluaiz-pg-rep", "pg_isready", "-U", "postgres"], capture_output=True).returncode == 0:
            break
        time.sleep(1)

    p, lf = start_server(home, OUT / "live_replica.log")
    try:
        tok = token_of(home)
        out["set_store"] = cep(tok, "storage.set_store", {
            "kind": "sql", "name": "pg_rep", "url": f"postgres://postgres:{DB_PASS}@127.0.0.1:15433/cluaiz_rep",
            "connect_timeout_seconds": 1, "down_for_seconds": 2,
        }).get("result")
        out["set_rule"] = cep(tok, "storage.set_rule", {
            "level": "default", "rule": {"primary": "files", "replicas": ["pg_rep"]}
        }).get("result")
        s1 = cep(tok, "sessions.create", {"title": "rep-outbox"})["result"]["id"]
        cep(tok, "sessions.put_messages", {"session_id": s1, "messages": [{"id": "m_up_1", "role": "user", "content": "up msg 1"}]})
        n_up = cep(tok, "notes.create", {"text": "note_up_1", "scope": "global"})
        out["sync_status_initial"] = cep(tok, "storage.sync_status", {}).get("result")

        # Stop replica Postgres
        subprocess.run(["sudo", "docker", "stop", "cluaiz-pg-rep"], check=True)
        put1 = cep(tok, "sessions.put_messages", {"session_id": s1, "messages": [{"id": "m_down_1", "role": "user", "content": "down msg 1"}]})
        put2 = cep(tok, "sessions.put_messages", {"session_id": s1, "messages": [{"id": "m_down_2", "role": "user", "content": "down msg 2"}]})
        n_down = cep(tok, "notes.create", {"text": "note_down_1", "scope": "global"})
        down_note_id = n_down.get("result", {}).get("note", {}).get("id")
        sync_down = task_wait(tok, "storage.sync_now", {})
        status_down = cep(tok, "storage.sync_status", {}).get("result")

        # Restart replica Postgres & replay with empty {} params
        subprocess.run(["sudo", "docker", "start", "cluaiz-pg-rep"], check=True)
        for _ in range(30):
            if subprocess.run(["sudo", "docker", "exec", "cluaiz-pg-rep", "pg_isready", "-U", "postgres"], capture_output=True).returncode == 0:
                break
            time.sleep(1)

        sync_rec_1 = task_wait(tok, "storage.sync_now", {})
        time.sleep(1.5)
        status_rec_1 = cep(tok, "storage.sync_status", {}).get("result")
        sync_rec_2 = task_wait(tok, "storage.sync_now", {})
        status_rec_2 = cep(tok, "storage.sync_status", {}).get("result")

        def psql_q(sql: str):
            r = subprocess.run(
                ["sudo", "docker", "exec", "cluaiz-pg-rep", "psql", "-U", "postgres", "-d", "cluaiz_rep", "-t", "-A", "-c", sql],
                capture_output=True, text=True,
            )
            return {"rc": r.returncode, "out": r.stdout.strip(), "err": r.stderr.strip()}

        out["outage_and_replay"] = {
            "session_id": s1,
            "up_note_id": n_up.get("result", {}).get("note", {}).get("id"),
            "down_note_id": down_note_id,
            "put1_ok": "result" in put1,
            "put2_ok": "result" in put2,
            "note_down_ok": "result" in n_down,
            "sync_while_down": sync_down,
            "status_while_down": status_down,
            "sync_rec_1": sync_rec_1,
            "status_after_rec_1": status_rec_1,
            "sync_rec_2": sync_rec_2,
            "status_after_rec_2": status_rec_2,
            "psql_events_summary": psql_q("SELECT count(*), count(DISTINCT id) FROM cluaiz_events;"),
            "psql_duplicate_event_ids": psql_q("SELECT id, count(*) FROM cluaiz_events GROUP BY id HAVING count(*) > 1;"),
            "psql_specific_msg_events": psql_q("SELECT id, seq, kind FROM cluaiz_events WHERE id IN ('m_up_1','m_down_1','m_down_2') OR id LIKE 'ev_%' ORDER BY seq;"),
            "psql_notes": psql_q("SELECT id, org_id FROM cluaiz_records WHERE kind='note' ORDER BY id;"),
            "psql_duplicate_note_ids": psql_q("SELECT id, count(*) FROM cluaiz_records WHERE kind='note' GROUP BY id HAVING count(*) > 1;"),
        }
    finally:
        stop_server(p, lf)
        subprocess.run(["sudo", "docker", "rm", "-f", "cluaiz-pg-rep"], capture_output=True)
    return out


def test_multiorg_copy_exact():
    home = pathlib.Path.home() / "r139" / "home_multiorg"
    fresh_home(home)
    out = {}
    p, lf = start_server(home, OUT / "live_multiorg.log")
    try:
        tok = token_of(home)
        org2 = cep(tok, "orgs.create", {"name": "MultiOrg R139"}).get("result")
        proj = cep(tok, "projects.create", {"name": "MultiOrg Proj"})["result"]
        cep(tok, "workspace.set", {"path": proj["work_dir"]})
        y = "automation: cluaiz.automation/1\nname: multiorg_auto\non:\n  - manual: {}\nsteps:\n  - id: s1\n    set:\n      x: 1\n"
        out["save"] = cep(tok, "automations.save", {"text": y, "format": "yaml", "permissions_confirmed": True}).get("result")
        out["run"] = task_wait(tok, "automations.run", {"name": "multiorg_auto"}).get("result")
        db_path = (pathlib.Path.home() / "r139" / "multiorg_sq.db").as_posix()
        cep(tok, "storage.set_store", {"kind": "sql", "name": "sq_multi", "url": f"sqlite:{db_path}"})
        out["copy_result"] = task_wait(tok, "storage.copy", {"from": "files", "to": "sq_multi"})
        out["org2"] = org2
    finally:
        stop_server(p, lf)
    return out


def test_embedding_retrieval():
    # Only run if an embedding model is present in MODELS
    emb_dir = MODELS / "embedding"
    has_emb = emb_dir.exists() and any(emb_dir.iterdir())
    if not has_emb:
        return {"status": "BLOCKED", "reason": f"No embedding model installed under {emb_dir}; run on L4 where cached embedding model exists"}
    home = pathlib.Path.home() / "r139" / "home_emb"
    fresh_home(home)
    out = {}
    p, lf = start_server(home, OUT / "live_emb.log")
    try:
        tok = token_of(home)
        s1 = cep(tok, "sessions.create", {"title": "emb-retrieval"})["result"]["id"]
        put = cep(tok, "embeddings.put_document", {
            "session_id": s1, "ref": "r139-known-ref",
            "text": "Quantum zebra photonics documentation reference r139 unique token."
        })
        st = None
        for _ in range(30):
            st = cep(tok, "embeddings.status", {"session_id": s1}).get("result", {})
            doc_cov = st.get("session", {}).get("document", {})
            if doc_cov.get("embedded", 0) >= 1:
                break
            time.sleep(0.5)
        search_before = cep(tok, "embeddings.search", {"query": "Quantum zebra photonics documentation", "session_id": s1})
        retract = cep(tok, "embeddings.retract_document", {"session_id": s1, "ref": "r139-known-ref"})
        search_after = cep(tok, "embeddings.search", {"query": "Quantum zebra photonics documentation", "session_id": s1})
        out = {
            "put": put,
            "status_before_search": st,
            "search_before_retract": search_before,
            "retrieved_expected_ref": any(r.get("item") == "r139-known-ref" for r in search_before.get("result", {}).get("results", [])),
            "retract": retract,
            "search_after_retract": search_after,
        }
    finally:
        stop_server(p, lf)
    return out


def main():
    res = {
        "rerun_from": test_rerun_from_both_modes(),
        "stores": [
            test_store_restore_and_enable_disable("sqlite", "sql", f"sqlite:{(pathlib.Path.home() / 'r139' / 'store_sqlite.db').as_posix()}", None),
            test_store_restore_and_enable_disable("mysql", "sql", f"mysql://root:{DB_PASS}@127.0.0.1:13306/cluaiz_r139", None),
            test_store_restore_and_enable_disable("mongodb", "document", "mongodb://127.0.0.1:37017", "cluaiz_r139"),
        ],
        "replica_outbox": test_replica_outbox_empty_params(),
        "multiorg_copy": test_multiorg_copy_exact(),
        "embedding_retrieval": test_embedding_retrieval(),
    }
    (OUT / "cpu_recheck.json").write_text(json.dumps(res, indent=2), encoding="utf-8")
    print("CPU_RECHECK_COMPLETE")


if __name__ == "__main__":
    main()
