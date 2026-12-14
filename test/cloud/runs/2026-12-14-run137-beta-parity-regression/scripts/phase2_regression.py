import json
import os
import pathlib
import shutil
import subprocess
import sys
import threading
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
    raise RuntimeError(f"server failed: {log_path}")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req_raw(path: str, body=None, token=None, timeout=240, extra_headers=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if extra_headers:
        headers.update(extra_headers)
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", errors="replace")


def req(path: str, body=None, token=None, timeout=240):
    st, txt = req_raw(path, body, token, timeout=timeout)
    try:
        return json.loads(txt)
    except Exception:
        return {"status": st, "raw": txt}


def cep(token: str, method: str, params=None, timeout=240):
    return req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token, timeout=timeout)


def task_wait(token: str, method: str, params: dict, max_wait_polls=120):
    res = cep(token, method, params)
    if "error" in res or "status" in res:
        return res
    tid = res["result"]["task"]["task_id"]
    for _ in range(max_wait_polls):
        g = cep(token, "tasks.get", {"task_id": tid})["result"]
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.5)
    return cep(token, "tasks.result", {"task_id": tid})


def main():
    home = pathlib.Path.home() / "r137" / "home_p2"
    fresh_home(home)
    out = {}

    p, lf = start_server(home, OUT / "p2_server_1.log")
    try:
        tok = token_of(home)

        # 1. rpc.discover
        disc = cep(tok, "rpc.discover")
        methods = [m.get("name") for m in disc.get("result", {}).get("methods", [])]
        out["rpc_discover"] = {"ok": "result" in disc, "count": len(methods), "methods": methods}

        # 2. Sessions lifecycle: create, header, set_header, page, messages, delete
        s1 = cep(tok, "sessions.create", {"title": "p2-s1"})["result"]["id"]
        s_del = cep(tok, "sessions.create", {"title": "p2-delete-me"})["result"]["id"]
        hdr1 = cep(tok, "sessions.header", {"session_id": s1})
        shdr = cep(tok, "sessions.set_header", {"session_id": s1, "title": "p2-s1-renamed"})
        # Streaming vs non-streaming chat
        c_non = req("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "stream": False, "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Say NONSTREAM_OK."}],
        }, tok)
        st_status, st_body = req_raw("/v1/chat/completions", {
            "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s1, "history": "engine",
            "stream": True, "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Say STREAM_OK."}],
        }, tok)
        pg = cep(tok, "sessions.page", {"session_id": s1, "limit": 10})
        msgs = cep(tok, "sessions.messages", {"session_id": s1})
        del_r = cep(tok, "sessions.delete", {"session_id": s_del})
        out["sessions_and_chat"] = {
            "hdr_ok": "result" in hdr1,
            "set_hdr_ok": "result" in shdr,
            "non_stream_ok": "choices" in c_non,
            "stream_status": st_status,
            "stream_has_data": "data:" in st_body and "[DONE]" in st_body,
            "page_ok": "result" in pg,
            "msgs_count": len(msgs.get("result", {}).get("messages", [])),
            "delete_ok": "error" not in del_r,
        }

        # 3. Agents: set, nested agent, get, list, run, delete
        a1 = cep(tok, "agents.set", {
            "session_id": s1, "name": "raman", "description": "CTO",
            "model": "qwen3-0.6b-gguf-Q4_K_M",
            "instructions": "Answer in under 8 words.",
        })
        a_sub = cep(tok, "agents.set", {
            "session_id": s1, "name": "raman/sub", "description": "Sub-agent",
            "model": "qwen3-0.6b-gguf-Q4_K_M",
            "instructions": "Say SUB_OK.",
        })
        a_get = cep(tok, "agents.get", {"session_id": s1, "name": "raman"})
        a_list = cep(tok, "agents.list", {"session_id": s1})
        a_run = cep(tok, "agents.run", {"session_id": s1, "name": "raman", "message": "Say RAMAN_OK.", "max_tokens": 24})
        a_run_sub = cep(tok, "agents.run", {"session_id": s1, "name": "raman/sub", "message": "Hello.", "max_tokens": 24})
        a_del = cep(tok, "agents.delete", {"session_id": s1, "name": "raman"})
        out["agents"] = {
            "set_ok": "result" in a1,
            "nested_set_ok": "result" in a_sub,
            "get_ok": "result" in a_get,
            "list_count": len(a_list.get("result", {}).get("agents", [])),
            "run_ok": "result" in a_run,
            "run_answer": a_run.get("result", {}).get("answer"),
            "run_sub_ok": "result" in a_run_sub,
            "delete_ok": "result" in a_del,
        }

        # 4. Projects, file ops (inside + forbidden outside), embeddings/documents, and rename while automation runs
        proj = cep(tok, "projects.create", {"name": "P2 Auto Proj"})
        pid = proj["result"]["id"]
        pdir = proj["result"]["work_dir"]
        prev = proj["result"]["revision"]
        cep(tok, "workspace.set", {"path": pdir})
        fw = cep(tok, "fs.write", {"path": f"{pdir}/doc.txt", "text": "Cluaiz supports Postgres MySQL MongoDB and SQLite."})
        fr = cep(tok, "fs.read", {"path": f"{pdir}/doc.txt"})
        f_out = cep(tok, "fs.read", {"path": "/etc/passwd"})

        emb_put = cep(tok, "embeddings.put_document", {
            "session_id": s1, "id": "doc-1", "title": "Storage parity",
            "text": "Cluaiz parity supports SQLite PostgreSQL MySQL and MongoDB.",
        })
        emb_stat = cep(tok, "embeddings.status")
        emb_search = cep(tok, "embeddings.search", {"query": "PostgreSQL parity"})
        emb_ret = cep(tok, "embeddings.retract_document", {"session_id": s1, "id": "doc-1"})

        # Automations: schema, nodes, validate, save, get, list, explain, enable/disable, run, runs, run_get, rerun_from, rename while running, cancel
        a_schema = cep(tok, "automations.schema")
        a_nodes = cep(tok, "automations.nodes")
        slow_yaml = (
            "automation: cluaiz.automation/1\n"
            "name: p2_slow\n"
            "triggers:\n"
            "  - schedule: \"0 * * * *\"\n"
            "steps:\n"
            "  - id: s1\n"
            "    set: { x: 1 }\n"
            "  - id: wait_step\n"
            "    model: qwen3-0.6b-gguf-Q4_K_M\n"
            "    prompt: Write numbers from 1 to 20 separated by commas.\n"
        )
        a_val = cep(tok, "automations.validate", {"text": slow_yaml, "format": "yaml"})
        a_save = cep(tok, "automations.save", {"text": slow_yaml, "format": "yaml", "permissions_confirmed": True})
        if "error" in a_save:
            # fallback without schedule trigger if permission format differs
            slow_yaml = "automation: cluaiz.automation/1\nname: p2_slow\nsteps:\n  - id: s1\n    set: { x: 1 }\n  - id: wait_step\n    model: qwen3-0.6b-gguf-Q4_K_M\n    prompt: Write 1 to 15.\n"
            a_save = cep(tok, "automations.save", {"text": slow_yaml, "format": "yaml"})
        a_get = cep(tok, "automations.get", {"name": "p2_slow"})
        a_exp = cep(tok, "automations.explain", {"name": "p2_slow"})
        a_dis = cep(tok, "automations.disable", {"name": "p2_slow"})
        a_en = cep(tok, "automations.enable", {"name": "p2_slow"})

        # Start slow run, rename project mid-run!
        run_start = cep(tok, "automations.run", {"name": "p2_slow"})
        ren_mid = cep(tok, "projects.update", {"id": pid, "revision": prev, "name": "P2 Auto Renamed"})
        tid = run_start.get("result", {}).get("task", {}).get("task_id")
        run_id = run_start.get("result", {}).get("run_id")
        if tid:
            for _ in range(120):
                g = cep(tok, "tasks.get", {"task_id": tid})["result"]
                if g.get("status") not in ("working", "submitted"):
                    break
                time.sleep(0.5)
        a_runs = cep(tok, "automations.runs", {"name": "p2_slow"})
        a_rget = cep(tok, "automations.run_get", {"run_id": run_id}) if run_id else {}
        a_rerun = task_wait(tok, "automations.rerun_from", {"run_id": run_id, "step_id": "s1"}) if run_id else {}

        # Cancel test
        run2 = cep(tok, "automations.run", {"name": "p2_slow"})
        tid2 = run2.get("result", {}).get("task", {}).get("task_id")
        cancel_res = cep(tok, "tasks.cancel", {"task_id": tid2}) if tid2 else {}

        out["projects_fs_emb_auto"] = {
            "fs_write_ok": "result" in fw,
            "fs_read_ok": "result" in fr,
            "fs_outside_error": f_out.get("error"),
            "emb_put_ok": "result" in emb_put,
            "emb_status_ok": "result" in emb_stat,
            "emb_search_res": emb_search,
            "emb_retract_ok": "result" in emb_ret,
            "schema_ok": "result" in a_schema,
            "nodes_ok": "result" in a_nodes,
            "validate_ok": a_val.get("result", {}).get("valid"),
            "save_res": a_save,
            "get_ok": "result" in a_get,
            "explain_ok": "result" in a_exp,
            "disable_res": a_dis,
            "enable_res": a_en,
            "rename_while_running": ren_mid,
            "runs_count": len(a_runs.get("result", {}).get("runs", [])),
            "run_get_status": a_rget.get("result", {}).get("status"),
            "rerun_from_res": a_rerun,
            "cancel_res": cancel_res,
        }

        # 5. Tools, MCP HTTP endpoint, approvals, activity
        t_list = cep(tok, "tools.list")
        t_disc = cep(tok, "tools.discover")
        ap_list = cep(tok, "approvals.list")
        act_ov = cep(tok, "activity.overview")
        act_use = cep(tok, "activity.usage.get")
        mcp_st, mcp_disc = req_raw("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}, tok)

        # 6. Config get/set + retired alias rejection + persistence
        cfg_get = cep(tok, "config.get")
        cfg_set = cep(tok, "config.set", {"section": "context", "patch": {"notes_max": 5}})
        cfg_retired = cep(tok, "config.set", {"section": "context", "patch": {"notesMax": 5}})
        cfg_bad_sec = cep(tok, "config.set", {"section": "llama", "patch": {"n_ctx": 2048}})
        out["tools_mcp_config"] = {
            "tools_list_ok": "result" in t_list,
            "tools_discover_ok": "result" in t_disc,
            "approvals_list_ok": "result" in ap_list,
            "activity_ok": "result" in act_ov and "result" in act_use,
            "mcp_status": mcp_st,
            "mcp_body_prefix": mcp_disc[:400],
            "cfg_get_ok": "result" in cfg_get,
            "cfg_set_ok": "result" in cfg_set,
            "cfg_retired_error": cfg_retired.get("error"),
            "cfg_bad_section_error": cfg_bad_sec.get("error"),
        }
    finally:
        stop_server(p, lf)

    # Restart & check persistence of automation run state, project rename, config
    p2, lf2 = start_server(home, OUT / "p2_server_restart.log")
    try:
        tok2 = token_of(home)
        cfg2 = cep(tok2, "config.get")
        projs2 = cep(tok2, "projects.list")
        pdir2 = projs2["result"]["projects"][0]["work_dir"]
        cep(tok2, "workspace.set", {"path": pdir2})
        runs2 = cep(tok2, "automations.runs", {"name": "p2_slow"})
        out["after_restart"] = {
            "notes_max": cfg2.get("result", {}).get("context", {}).get("notes_max"),
            "project_name": projs2["result"]["projects"][0]["name"],
            "runs_count": len(runs2.get("result", {}).get("runs", [])),
        }
    finally:
        stop_server(p2, lf2)

    (OUT / "p2_regression.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("PHASE2_REGRESSION_COMPLETE")


if __name__ == "__main__":
    main()
