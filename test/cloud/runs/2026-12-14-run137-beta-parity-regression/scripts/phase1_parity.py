import concurrent.futures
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


def seed_all_12_kinds(tok: str):
    seed = {}
    # 1. user, org, org_rules
    me = cep(tok, "users.me")
    personal_org = me["result"]["orgs"][0]["id"]
    seed["orgs_set"] = cep(tok, "orgs.set", {"org_id": personal_org, "rules": "# R137 Org Rules\nStay factual."})

    # 2. session + stateful chat + sessionless chat (activity)
    s1 = cep(tok, "sessions.create", {"title": "p1-seed-session"})["result"]["id"]
    seed["session_id"] = s1
    c_stateful = req("/v1/chat/completions", {
        "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
        "temperature": 0, "max_tokens": 16, "think_mode": "off",
        "messages": [{"role": "user", "content": "Say SEED_OK."}],
    }, tok)
    c_sessionless = req("/v1/chat/completions", {
        "model": "qwen3-0.6b-gguf-Q4_K_M",
        "temperature": 0, "max_tokens": 16, "think_mode": "off",
        "messages": [{"role": "user", "content": "Say STATELESS_OK."}],
    }, tok)
    seed["stateful_ok"] = "choices" in c_stateful
    seed["sessionless_ok"] = "choices" in c_sessionless

    # 3. notes + note_sequence (create -> replace -> invalidate)
    n1 = cep(tok, "notes.create", {"text": "p1 note v1", "scope": "global"})
    n1_id = n1["result"]["note"]["id"]
    n2 = cep(tok, "notes.create", {"text": "p1 note v2 updated", "scope": "global", "replaces": n1_id})
    n3 = cep(tok, "notes.create", {"text": "p1 note temp", "scope": "global"})
    n3_id = n3["result"]["note"]["id"]
    cep(tok, "notes.invalidate", {"id": n3_id})
    seed["live_note_id"] = n2["result"]["note"]["id"]

    # 4. agent (nested inside s1)
    seed["agent_set"] = cep(tok, "agents.set", {
        "session_id": s1, "name": "helper", "description": "R137 helper",
        "instructions": "You are helper. Be concise."
    })

    # 5. project + project_memory
    proj = cep(tok, "projects.create", {"name": "P1 Parity Project"})
    pid = proj["result"]["id"]
    pdir = proj["result"]["work_dir"]
    seed["project_id"] = pid
    seed["project_dir"] = pdir
    seed["project_memory"] = cep(tok, "workspace.remember", {
        "path": pdir, "name": "parity-fact", "fact": "All 12 record kinds must copy.", "source": "r137"
    })
    cep(tok, "workspace.set", {"path": pdir})

    # 6. automation + automation_run
    auto_yaml = "automation: cluaiz.automation/1\nname: p1_auto\nsteps:\n  - set: { status_msg: p1_ok }\n"
    seed["auto_save"] = cep(tok, "automations.save", {"text": auto_yaml, "format": "yaml"})
    seed["auto_run"] = task_wait(tok, "automations.run", {"name": "p1_auto"})

    # 7. prompt overrides: edit -> edit2 -> reset -> history -> edit3
    p_before = cep(tok, "prompts.get", {"id": "tools.workspace"})
    cep(tok, "prompts.set", {"id": "tools.workspace", "text": "Override 1 for {{folder}}."})
    cep(tok, "prompts.set", {"id": "tools.workspace", "text": "Override 2 for {{folder}}."})
    p_hist_before_reset = cep(tok, "prompts.history", {"id": "tools.workspace"})
    cep(tok, "prompts.reset", {"id": "tools.workspace"})
    p_after_reset = cep(tok, "prompts.get", {"id": "tools.workspace"})
    p_set_active = cep(tok, "prompts.set", {"id": "tools.workspace", "text": "Active parity prompt for {{folder}}."})
    seed["prompt_cycle"] = {
        "default_overridden": p_before.get("result", {}).get("prompt", {}).get("overridden"),
        "hist_len_after_2_edits": len(p_hist_before_reset.get("result", {}).get("history", [])),
        "after_reset_overridden": p_after_reset.get("result", {}).get("prompt", {}).get("overridden"),
        "active_overridden": p_set_active.get("result", {}).get("prompt", {}).get("overridden"),
    }
    return seed


def snapshot_all(tok: str, s1: str, pdir: str, personal_org: str):
    return {
        "session_msgs": len(cep(tok, "sessions.messages", {"session_id": s1}).get("result", {}).get("messages", [])),
        "sessions_count": len(cep(tok, "sessions.list").get("result", {}).get("sessions", [])),
        "notes": cep(tok, "notes.list").get("result", {}).get("notes", []),
        "agents": cep(tok, "agents.list", {"session_id": s1}).get("result", {}).get("agents", []),
        "projects": cep(tok, "projects.list").get("result", {}).get("projects", []),
        "project_memory": cep(tok, "workspace.memory", {"path": pdir}).get("result", {}).get("facts", []),
        "automations": cep(tok, "automations.list").get("result", {}).get("automations", []),
        "automation_runs": cep(tok, "automations.runs", {"name": "p1_auto"}).get("result", {}).get("runs", []),
        "prompt": cep(tok, "prompts.get", {"id": "tools.workspace"}).get("result", {}).get("prompt", {}),
        "prompt_history_len": len(cep(tok, "prompts.history", {"id": "tools.workspace"}).get("result", {}).get("history", [])),
        "org": cep(tok, "orgs.get", {"org_id": personal_org}).get("result", {}),
        "activity_overview": cep(tok, "activity.overview").get("result", {}),
    }


def test_backend(name: str, kind: str, url: str, database: str = None):
    home = pathlib.Path.home() / "r137" / f"home_p1_{name}"
    fresh_home(home)
    rec = {"backend": name, "kind": kind}

    p, lf = start_server(home, OUT / f"p1_{name}_1.log")
    try:
        tok = token_of(home)
        personal_org = cep(tok, "users.me")["result"]["orgs"][0]["id"]
        seed = seed_all_12_kinds(tok)
        rec["seed"] = seed
        snap_before = snapshot_all(tok, seed["session_id"], seed["project_dir"], personal_org)
        rec["snap_before"] = snap_before

        spec = {"kind": kind, "name": name, "url": url}
        if database:
            spec["database"] = database
        rec["set_store"] = cep(tok, "storage.set_store", spec)
        rec["copy_files_to_db_1"] = task_wait(tok, "storage.copy", {"from": "files", "to": name})
        rec["copy_files_to_db_2_idemp"] = task_wait(tok, "storage.copy", {"from": "files", "to": name})
        rec["switch_to_db"] = task_wait(tok, "storage.switch_primary", {"to": name})
    finally:
        stop_server(p, lf)

    # Restart with DB as primary
    p2, lf2 = start_server(home, OUT / f"p1_{name}_db_primary.log")
    try:
        tok2 = token_of(home)
        rec["snap_on_db_after_restart"] = snapshot_all(tok2, seed["session_id"], seed["project_dir"], personal_org)
        # Modify records while DB is primary
        rec["db_modify_note"] = cep(tok2, "notes.create", {"text": f"created on {name} primary", "scope": "global"})
        rec["db_modify_prompt"] = cep(tok2, "prompts.set", {"id": "tools.workspace", "text": f"Modified on {name} for {{{{folder}}}}."})
        rec["db_modify_auto_run"] = task_wait(tok2, "automations.run", {"name": "p1_auto"})
        rec["db_modify_chat"] = req("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": seed["session_id"], "history": "engine",
            "temperature": 0, "max_tokens": 16, "think_mode": "off",
            "messages": [{"role": "user", "content": f"Say DB_{name}_OK."}],
        }, tok2)
        rec["copy_db_to_files"] = task_wait(tok2, "storage.copy", {"from": name, "to": "files"})
        rec["switch_to_files"] = task_wait(tok2, "storage.switch_primary", {"to": "files"})
    finally:
        stop_server(p2, lf2)

    # Restart back on Files primary
    p3, lf3 = start_server(home, OUT / f"p1_{name}_files_restored.log")
    try:
        tok3 = token_of(home)
        rec["snap_after_roundtrip_files"] = snapshot_all(tok3, seed["session_id"], seed["project_dir"], personal_org)
    finally:
        stop_server(p3, lf3)

    (OUT / f"p1_{name}.json").write_text(json.dumps(rec, indent=2), encoding="utf-8")
    return rec


def test_replica_outbox_and_concurrency():
    home = pathlib.Path.home() / "r137" / "home_p1_replica"
    fresh_home(home)
    out = {}
    # Start dedicated replica Postgres container on 15433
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

    p, lf = start_server(home, OUT / "p1_replica.log")
    try:
        tok = token_of(home)
        out["set_store_rep"] = cep(tok, "storage.set_store", {
            "kind": "sql", "name": "pg_rep", "url": f"postgres://postgres:{db_pass}@127.0.0.1:15433/cluaiz_rep",
            "connect_timeout_seconds": 1, "down_for_seconds": 2
        })
        out["set_rule_rep"] = cep(tok, "storage.set_rule", {
            "level": "default", "rule": {"primary": "files", "replicas": ["pg_rep"]}
        })
        s_rep = cep(tok, "sessions.create", {"title": "rep-test"})["result"]["id"]
        # Seed 1 message with replica UP
        out["put_msg_rep_up"] = cep(tok, "sessions.put_messages", {
            "session_id": s_rep, "messages": [{"role": "user", "content": "msg before replica stop"}], "write_id": "w1"
        })
        # Stop replica -> write -> observe caller response and outbox status
        subprocess.run(["sudo", "docker", "stop", "cluaiz-pg-rep"], check=True)
        out["put_msg_rep_down"] = cep(tok, "sessions.put_messages", {
            "session_id": s_rep, "messages": [{"role": "user", "content": "msg while replica down"}], "write_id": "w2"
        })
        out["note_rep_down"] = cep(tok, "notes.create", {"text": "note while replica down", "scope": "global"})
        out["sync_status_while_down"] = cep(tok, "storage.sync_status")

        # Start replica -> recover/sync -> verify zero duplicates
        subprocess.run(["sudo", "docker", "start", "cluaiz-pg-rep"], check=True)
        for _ in range(30):
            r = subprocess.run(["sudo", "docker", "exec", "cluaiz-pg-rep", "pg_isready", "-U", "postgres"], capture_output=True)
            if r.returncode == 0:
                break
            time.sleep(1)
        time.sleep(3)
        out["sync_now_recover"] = task_wait(tok, "storage.sync_now", {})
        out["sync_status_recovered"] = cep(tok, "storage.sync_status")
        out["msgs_after_recover"] = cep(tok, "sessions.messages", {"session_id": s_rep})

        # Concurrent writes test (6 parallel puts on same session)
        s_conc = cep(tok, "sessions.create", {"title": "concurrent-writes"})["result"]["id"]
        def put_one(idx: int):
            return cep(tok, "sessions.put_messages", {
                "session_id": s_conc,
                "messages": [{"role": "user", "content": f"concurrent-{idx}"}],
                "write_id": f"cw-{idx}"
            })
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as ex:
            out["concurrent_puts"] = list(ex.map(put_one, range(6)))
        evs = cep(tok, "sessions.events", {"session_id": s_conc})
        out["concurrent_events_seqs"] = [e.get("seq") for e in evs.get("result", {}).get("events", [])]
    finally:
        stop_server(p, lf)
        subprocess.run(["sudo", "docker", "rm", "-f", "cluaiz-pg-rep"], capture_output=True)

    (OUT / "p1_replica_concurrency.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


def test_multiorg():
    home = pathlib.Path.home() / "r137" / "home_p1_multiorg"
    fresh_home(home)
    out = {}
    p, lf = start_server(home, OUT / "p1_multiorg.log")
    try:
        tok = token_of(home)
        org2 = cep(tok, "orgs.create", {"name": "Second Org Beta"})
        out["org2_create"] = org2
        org2_id = org2.get("result", {}).get("id")
        if org2_id:
            cep(tok, "orgs.switch", {"org_id": org2_id})
            s_org2 = cep(tok, "sessions.create", {"title": "org2-secret-chat"})["result"]["id"]
            # Second API key user (not in org2) checks isolation
            tk = cep(tok, "tokens.create", {"name": "outsider"})
            out["token_create"] = {"has_key": bool(tk.get("result", {}).get("token"))}
            outsider_tok = tk.get("result", {}).get("token")
            if outsider_tok:
                out["outsider_read_org2_session"] = cep(outsider_tok, "sessions.messages", {"session_id": s_org2})
                out["outsider_list_orgs"] = cep(outsider_tok, "orgs.list")

        # Multi-org home + native automation + storage.copy expected refusal check
        proj = cep(tok, "projects.create", {"name": "MultiOrg Auto Proj"})
        pdir = proj["result"]["work_dir"]
        cep(tok, "workspace.set", {"path": pdir})
        auto_yaml = "automation: cluaiz.automation/1\nname: multiorg_auto\nsteps:\n  - set: { v: 1 }\n"
        out["multiorg_auto_save"] = cep(tok, "automations.save", {"text": auto_yaml, "format": "yaml"})
        out["multiorg_auto_run"] = task_wait(tok, "automations.run", {"name": "multiorg_auto"})
        db_path = (home.parent / "multiorg.db").as_posix()
        cep(tok, "storage.set_store", {"kind": "sql", "name": "sq", "url": f"sqlite:{db_path}"})
        out["multiorg_storage_copy"] = task_wait(tok, "storage.copy", {"from": "files", "to": "sq"})
    finally:
        stop_server(p, lf)

    (OUT / "p1_multiorg.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    return out


if __name__ == "__main__":
    summary = {}
    db_pass = os.environ["CLUAIZ_TEST_DB_PASS"]
    sqlite_db = (pathlib.Path.home() / "r137" / "p1_sqlite.db").as_posix()
    for bname, bkind, burl, bdb in [
        ("sqlite", "sql", f"sqlite:{sqlite_db}", None),
        ("postgres", "sql", f"postgres://postgres:{db_pass}@127.0.0.1:15432/cluaiz_p1", None),
        ("mysql", "sql", f"mysql://root:{db_pass}@127.0.0.1:13306/cluaiz_p1", None),
        ("mongodb", "document", "mongodb://127.0.0.1:37017", "cluaiz_p1"),
    ]:
        # Precreate postgres/mysql p1 DBs
        if bname == "postgres":
            subprocess.run(["sudo", "docker", "exec", "cluaiz-pg", "psql", "-U", "postgres", "-c", "CREATE DATABASE cluaiz_p1;"], capture_output=True)
        elif bname == "mysql":
            subprocess.run(["sudo", "docker", "exec", "cluaiz-mysql", "mariadb", "-u", "root", f"--password={db_pass}", "-e", "CREATE DATABASE IF NOT EXISTS cluaiz_p1;"], capture_output=True)
        r = test_backend(bname, bkind, burl, bdb)
        summary[bname] = {
            "copy_1_not_copied": r["copy_files_to_db_1"].get("result", {}).get("records", {}).get("not_copied"),
            "copy_1_counts": r["copy_files_to_db_1"].get("result", {}).get("records", {}).get("copied"),
            "copy_1_err": r["copy_files_to_db_1"].get("error"),
            "switch_to_db": r["switch_to_db"].get("result", {}).get("switched"),
            "copy_back_not_copied": r["copy_db_to_files"].get("result", {}).get("records", {}).get("not_copied"),
            "switch_to_files": r["switch_to_files"].get("result", {}).get("switched"),
        }
        print(f"DONE_BACKEND={bname}")

    test_replica_outbox_and_concurrency()
    print("DONE_REPLICA_CONCURRENCY")
    test_multiorg()
    print("DONE_MULTIORG")
    (OUT / "p1_summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print("PHASE1_PARITY_COMPLETE")
