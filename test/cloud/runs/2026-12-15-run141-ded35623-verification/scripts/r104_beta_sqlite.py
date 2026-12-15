#!/usr/bin/env python3
"""Run 141 full CPU beta regression: built-in tools, memory, workspace rename, SQLite parity."""
import json
import pathlib
import sqlite3
import subprocess
import sys
import time
import urllib.error
import urllib.request

BIN = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve()
HOME_BETA = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, log_path: pathlib.Path):
    env = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(home),
        "CLUAIZ_PORT": str(PORT),
        "CLUAIZ_NONINTERACTIVE": "1",
    }
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "-vv", "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(90):
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=2) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    raise RuntimeError(f"server failed to start: {log_path}")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=15)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req(path: str, body=None, token=None, timeout=300):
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


def main():
    out = {
        "tools_journey": [],
        "memory_journey": {},
        "workspace_journey": {},
        "sqlite_storage": {},
    }

    p, lf = start_server(HOME_BETA, OUT / "beta_server_1.log")
    try:
        tok = token_of(HOME_BETA)
        installed = [m.get("id") for m in cep(tok, "models.list").get("result", [])]
        out["models_list"] = installed
        model_4b = next((m for m in installed if "4b" in m.lower()), None) or (installed[0] if installed else None)
        out["selected_tools_model"] = model_4b

        # 1. Workspace create + project file + memory + rule + automation
        proj = cep(tok, "projects.create", {"name": "Beta Journey 141"})
        out["workspace_journey"]["create"] = proj
        p_info = proj.get("result", {})
        pid = p_info.get("id")
        p_dir = p_info.get("work_dir") or p_info.get("folder")
        p_rev = p_info.get("revision")

        out["workspace_journey"]["fs_write"] = cep(tok, "fs.write", {
            "path": f"{p_dir}/hello.txt",
            "text": "hello beta 141\n",
        })
        out["workspace_journey"]["workspace_remember"] = cep(tok, "workspace.remember", {
            "path": p_dir,
            "name": "build-tool",
            "fact": "Use cargo build -p cmd --release.",
            "source": "run141",
        })
        out["workspace_journey"]["fs_write_rule"] = cep(tok, "fs.write", {
            "path": f"{p_dir}/.agents/rules/style.md",
            "text": "---\ndescription: Style rule\ntrigger: model_decision\n---\nKeep functions concise and tested.\n",
        })

        # 2. Memory journey: notes create, update via replaces, delete via invalidate
        n1 = cep(tok, "notes.create", {"text": "Beta 141 preference concise replies.", "scope": "global", "kind": "preference"})
        out["memory_journey"]["notes_create"] = n1
        n1_id = n1.get("result", {}).get("note", {}).get("id")
        n2 = cep(tok, "notes.create", {"text": "Beta 141 preference very concise replies.", "scope": "global", "replaces": n1_id})
        out["memory_journey"]["notes_update"] = n2
        n_tmp = cep(tok, "notes.create", {"text": "Temporary note to delete in run 141.", "scope": "global"})
        out["memory_journey"]["notes_create_temp"] = n_tmp
        nt_id = n_tmp.get("result", {}).get("note", {}).get("id")
        out["memory_journey"]["notes_delete"] = cep(tok, "notes.invalidate", {"id": nt_id})

        # 3. Tools journey through chat (with 4B model)
        s_tools = cep(tok, "sessions.create", {"title": "r141-builtin-tools"})["result"]["id"]
        tool_prompts = [
            ("remember", "Call the remember tool right now with text 'My favourite colour is cobalt blue' and scope 'global'."),
            ("recall", "Call the recall tool right now to search for 'cobalt blue'."),
            ("open_memory", "Call the open_memory tool right now to read project memory."),
            ("read_item", "Call the read_item tool right now to read the rule named 'style'."),
            ("task_update", "Call the task_update tool right now to record a task item 'Verify beta tools' as in_progress."),
            ("forget", "Call the forget tool right now to remove or forget the note about 'cobalt blue'."),
        ]
        for target_tool, prompt in tool_prompts:
            req_body = {
                "model": model_4b,
                "session_id": s_tools,
                "project_id": pid,
                "history": "engine",
                "temperature": 0,
                "max_tokens": 256,
                "think_mode": "off",
                "messages": [{"role": "user", "content": prompt}],
            }
            resp = req("/v1/chat/completions", req_body, tok, timeout=600)
            req_id = resp.get("id")
            rep = cep(tok, "context.report", {"chat_id": s_tools, "request_id": req_id}) if req_id else {}
            bound = rep.get("result", {}).get("context_report", {}).get("tools", {}).get("bound")
            out["tools_journey"].append({
                "target_tool": target_tool,
                "bound_tools": bound,
                "response": resp,
            })

        msgs_tools = cep(tok, "sessions.messages", {"session_id": s_tools})
        evs_tools = cep(tok, "sessions.events", {"session_id": s_tools})
        observed_tool_calls = []
        observed_tool_results = []
        for ev in evs_tools.get("result", {}).get("events", []):
            kind = ev.get("kind") or ev.get("type")
            if "tool" in str(kind).lower():
                observed_tool_calls.append({"kind": kind, "data": ev})
        for m in msgs_tools.get("result", {}).get("messages", []):
            if m.get("role") == "assistant" and m.get("tool_calls"):
                for tc in m["tool_calls"]:
                    observed_tool_calls.append(tc.get("function", {}).get("name") or tc.get("name"))
            if m.get("role") == "tool":
                observed_tool_results.append({
                    "name": m.get("name"),
                    "content": (m.get("content") or "")[:300],
                })
        out["tools_summary"] = {
            "observed_tool_calls": observed_tool_calls,
            "observed_tool_results": observed_tool_results,
            "events_kinds": [ev.get("kind") or ev.get("type") for ev in evs_tools.get("result", {}).get("events", [])],
        }

        # 4. Workspace rename & check memory follows rename
        ren = cep(tok, "projects.update", {"id": pid, "revision": p_rev, "name": "Beta Journey 141 Renamed"})
        out["workspace_journey"]["rename"] = ren
        new_dir = ren.get("result", {}).get("work_dir") or ren.get("result", {}).get("folder")
        out["workspace_journey"]["fs_list_after_rename"] = cep(tok, "fs.list", {"path": new_dir, "recursive": False})
        out["workspace_journey"]["workspace_memory_after_rename"] = cep(tok, "workspace.memory", {"path": new_dir})

        # 5. Seed automation + run for SQLite parity check
        auto_yaml = "\n".join([
            "automation: cluaiz.automation/1",
            "name: sqlite_parity_auto",
            "on:",
            "  - manual: {}",
            "permissions:",
            "  methods: [notes.create]",
            "  scopes: [write]",
            "steps:",
            "  - id: s1",
            "    call: notes.create",
            "    with:",
            '      text: "sqlite parity seed note"',
            '      scope: "global"',
            "",
        ])
        out["sqlite_storage"]["workspace_set"] = cep(tok, "workspace.set", {"path": new_dir})
        out["sqlite_storage"]["auto_save"] = cep(tok, "automations.save", {"text": auto_yaml, "format": "yaml", "permissions_confirmed": True})
        out["sqlite_storage"]["auto_run"] = task_wait(tok, "automations.run", {"name": "sqlite_parity_auto"})

        # 6. Configure SQLite store, copy files -> sq, switch primary -> sq
        sq_path = HOME_BETA / "parity.db"
        out["sqlite_storage"]["set_store"] = cep(tok, "storage.set_store", {
            "kind": "sql", "name": "sq", "url": f"sqlite://{sq_path}",
        })
        out["sqlite_storage"]["test_store"] = cep(tok, "storage.test_store", {"name": "sq"})
        out["sqlite_storage"]["copy_files_to_sq"] = task_wait(tok, "storage.copy", {"from": "files", "to": "sq"})
        out["sqlite_storage"]["switch_to_sq"] = task_wait(tok, "storage.switch_primary", {"to": "sq"})
    finally:
        stop_server(p, lf)

    # Restart 1: verify memory, workspace, and SQLite primary persistence
    p2, lf2 = start_server(HOME_BETA, OUT / "beta_server_2_sqlite.log")
    try:
        tok2 = token_of(HOME_BETA)
        notes_db = cep(tok2, "notes.list")
        projs_db = cep(tok2, "projects.list")
        msgs_db = cep(tok2, "sessions.messages", {"session_id": s_tools})
        wdir_db = (projs_db.get("result", {}).get("projects") or [{}])[0].get("work_dir")
        if wdir_db:
            cep(tok2, "workspace.set", {"path": wdir_db})
        autos_db = cep(tok2, "automations.list", {})
        out["memory_journey"]["notes_list_after_restart"] = notes_db
        out["workspace_journey"]["projects_list_after_restart"] = projs_db
        out["memory_journey"]["workspace_memory_after_restart"] = cep(tok2, "workspace.memory", {"path": wdir_db}) if wdir_db else {}
        out["sqlite_storage"]["on_db_after_restart"] = {
            "notes_count": len(notes_db.get("result", {}).get("notes", [])),
            "projects_count": len(projs_db.get("result", {}).get("projects", [])),
            "session_msgs_count": len(msgs_db.get("result", {}).get("messages", [])),
            "automations_count": len(autos_db.get("result", {}).get("automations", [])),
        }
        # Edit state on SQLite primary, then copy back & switch primary -> files
        n_db = cep(tok2, "notes.create", {"text": "Created while SQLite is primary (run 141).", "scope": "global"})
        out["sqlite_storage"]["note_created_on_db"] = n_db
        out["sqlite_storage"]["copy_sq_to_files"] = task_wait(tok2, "storage.copy", {"from": "sq", "to": "files"})
        out["sqlite_storage"]["switch_to_files"] = task_wait(tok2, "storage.switch_primary", {"to": "files"})
    finally:
        stop_server(p2, lf2)

    # Restart 2: verify SQLite -> Files roundtrip persistence
    p3, lf3 = start_server(HOME_BETA, OUT / "beta_server_3_files.log")
    try:
        tok3 = token_of(HOME_BETA)
        notes_f = cep(tok3, "notes.list")
        projs_f = cep(tok3, "projects.list")
        wdir_f = (projs_f.get("result", {}).get("projects") or [{}])[0].get("work_dir")
        if wdir_f:
            cep(tok3, "workspace.set", {"path": wdir_f})
        autos_f = cep(tok3, "automations.list", {})
        con = sqlite3.connect(str(sq_path))
        row_cnt = con.execute("SELECT COUNT(*) FROM cluaiz_records").fetchone()[0]
        ev_cnt = con.execute("SELECT COUNT(*) FROM cluaiz_events").fetchone()[0]
        con.close()
        out["sqlite_storage"]["on_files_after_roundtrip_restart"] = {
            "notes": [n.get("text") for n in notes_f.get("result", {}).get("notes", [])],
            "projects_count": len(projs_f.get("result", {}).get("projects", [])),
            "automations_count": len(autos_f.get("result", {}).get("automations", [])),
            "sqlite_records_rows": row_cnt,
            "sqlite_events_rows": ev_cnt,
        }
    finally:
        stop_server(p3, lf3)

    (OUT / "beta_regression.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("BETA_REGRESSION_DONE")


if __name__ == "__main__":
    main()
