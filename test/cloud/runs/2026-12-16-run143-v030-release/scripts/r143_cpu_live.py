#!/usr/bin/env python3
"""Run 143 Phase 1 (CPU): Official v0.3.0 release binary live E2E + DB parity."""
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
HOME_CORE = pathlib.Path(sys.argv[3]).resolve()
HOME_DB = pathlib.Path(sys.argv[4]).resolve()
MODELS_CACHE = pathlib.Path(sys.argv[5]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def link_cached_models(home: pathlib.Path):
    """Link read-only GGUF chat & embedding caches into isolated CLUAIZ_HOME without touching ~/.cluaiz."""
    for sub in ("chat", "embedding"):
        src_dir = MODELS_CACHE / sub
        if not src_dir.is_dir():
            continue
        dst_dir = home / "models" / sub
        dst_dir.mkdir(parents=True, exist_ok=True)
        for item in src_dir.iterdir():
            dst = dst_dir / item.name
            if not dst.exists():
                os.symlink(item, dst)


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, log_path: pathlib.Path):
    env = {
        "PATH": f"{BIN.parent}:/usr/local/bin:/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(home),
        "CLUAIZ_PORT": str(PORT),
        "CLUAIZ_NONINTERACTIVE": "1",
        "NO_COLOR": "1",
    }
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "-vv", "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(90):
        if p.poll() is not None:
            lf.close()
            raise RuntimeError(f"server exited early rc={p.returncode}; see {log_path}")
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=2) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    stop_server(p, lf)
    raise RuntimeError(f"server health timeout: {log_path}")


def stop_server(p, lf):
    if p.poll() is None:
        p.terminate()
        try:
            p.wait(timeout=15)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
    lf.close()


def http_req(path: str, body=None, token=None, timeout=300, method=None, raw_bytes=False):
    data = None if body is None else json.dumps(body).encode("utf-8")
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req_obj = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req_obj, timeout=timeout) as resp:
            payload = resp.read()
            if raw_bytes:
                return {"status": resp.status, "bytes": payload, "content_type": resp.headers.get("Content-Type")}
            return json.loads(payload.decode("utf-8", errors="replace"))
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="replace")
        return {"http_error": e.code, "body": raw}
    except Exception as e:
        return {"exc": repr(e)}


def cep(token: str, method: str, params=None):
    return http_req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def task_wait(token: str, method: str, params: dict):
    res = cep(token, method, params)
    if "error" in res or "http_error" in res or "exc" in res:
        return res
    tid = res.get("result", {}).get("task", {}).get("task_id")
    if not tid:
        return res
    for _ in range(240):
        g = cep(token, "tasks.get", {"task_id": tid}).get("result", {})
        if g.get("status") not in ("working", "submitted"):
            break
        time.sleep(0.5)
    return cep(token, "tasks.result", {"task_id": tid})


def run_core_suite():
    out = {
        "health": {},
        "discover_count": 0,
        "removals": {},
        "tokens": {},
        "chat": {},
        "tools_journey": [],
        "memory_and_workspace": {},
        "automations": {},
        "embeddings": {},
        "speech": {},
        "restart_persistence": {},
    }

    link_cached_models(HOME_CORE)
    p, lf = start_server(HOME_CORE, OUT / "core_server_1.log")
    try:
        tok = token_of(HOME_CORE)
        out["health"] = http_req("/health", method="GET")
        disc = cep(tok, "rpc.discover")
        methods = [m.get("name") for m in disc.get("result", {}).get("methods", [])]
        out["discover_count"] = len(methods)

        # 1. Verify v0.3.0 method removals
        out["removals"]["flows.list"] = cep(tok, "flows.list")
        out["removals"]["memory.list"] = cep(tok, "memory.list")

        # 2. tokens.* create / list / show / scope check / rotate / revoke
        tc = cep(tok, "tokens.create", {"name": "r143-ro", "scopes": ["read"], "sources": "loopback"})
        ro_tok = tc.get("result", {}).get("token")
        out["tokens"]["create"] = {"ok": bool(ro_tok), "user": tc.get("result", {}).get("user")}
        out["tokens"]["list"] = cep(tok, "tokens.list")
        out["tokens"]["show"] = cep(tok, "tokens.show", {"name": "r143-ro"})
        if ro_tok:
            out["tokens"]["ro_read_models"] = "result" in cep(ro_tok, "models.list")
            out["tokens"]["ro_write_refused"] = cep(ro_tok, "notes.create", {"text": "should fail", "scope": "global"})
            out["tokens"]["ro_admin_refused"] = cep(ro_tok, "tokens.list")
            rot = cep(tok, "tokens.rotate", {"token": "r143-ro"})
            new_ro_tok = rot.get("result", {}).get("token")
            out["tokens"]["rotate_ok"] = bool(new_ro_tok)
            out["tokens"]["old_rejected_after_rotate"] = cep(ro_tok, "models.list")
            out["tokens"]["new_works_after_rotate"] = "result" in cep(new_ro_tok, "models.list") if new_ro_tok else False
            rev = cep(tok, "tokens.revoke", {"token": "r143-ro"})
            out["tokens"]["revoke_ok"] = "result" in rev
            out["tokens"]["revoked_rejected"] = cep(new_ro_tok, "models.list") if new_ro_tok else None

        # Check installed models (filter strictly by category!)
        mlist = cep(tok, "models.list").get("result", [])
        model_ids = [m.get("id") for m in mlist]
        chat_ids = [m.get("id") for m in mlist if m.get("category") == "chat"]
        embed_ids = [m.get("id") for m in mlist if m.get("category") == "embedding"]
        tts_ids = [m.get("id") for m in mlist if m.get("category") == "tts"]
        out["installed_models"] = [{"id": m.get("id"), "category": m.get("category"), "format": m.get("format")} for m in mlist]
        small_chat = next((m for m in chat_ids if "0.6b" in m.lower()), None) or (chat_ids[0] if chat_ids else None)
        tools_chat = next((m for m in chat_ids if "4b" in m.lower()), None) or small_chat
        embed_model = next((m for m in embed_ids if "bge" in m.lower() or "minilm" in m.lower()), None) or (embed_ids[0] if embed_ids else None)

        # 3. Chat non-stream + stream + context.report
        if small_chat:
            s_chat = cep(tok, "sessions.create", {"title": "r143-chat"})["result"]["id"]
            c_non = http_req("/v1/chat/completions", {
                "model": small_chat,
                "session_id": s_chat,
                "history": "engine",
                "temperature": 0,
                "max_tokens": 32,
                "think_mode": "off",
                "messages": [{"role": "user", "content": "Reply with one word: READY"}],
            }, tok, timeout=300)
            req_id = c_non.get("id")
            rep = cep(tok, "context.report", {"chat_id": s_chat, "request_id": req_id}) if req_id else {}

            # Streaming check
            req_obj = urllib.request.Request(
                f"{BASE}/v1/chat/completions",
                data=json.dumps({
                    "model": small_chat,
                    "session_id": s_chat,
                    "history": "engine",
                    "temperature": 0,
                    "max_tokens": 24,
                    "think_mode": "off",
                    "stream": True,
                    "messages": [{"role": "user", "content": "Say hello cleanly."}],
                }).encode("utf-8"),
                headers={"Content-Type": "application/json", "Authorization": f"Bearer {tok}"},
            )
            chunks = []
            try:
                with urllib.request.urlopen(req_obj, timeout=300) as resp:
                    for raw_line in resp:
                        line = raw_line.decode("utf-8", errors="replace").strip()
                        if line.startswith("data:"):
                            chunks.append(line)
            except Exception as e:
                chunks.append(f"EXC:{e!r}")
            out["chat"] = {
                "model": small_chat,
                "session_id": s_chat,
                "non_stream_ok": "choices" in c_non,
                "non_stream_reply": (c_non.get("choices") or [{}])[0].get("message", {}).get("content"),
                "context_report_ok": "result" in rep,
                "stream_chunks": len(chunks),
                "stream_done": any("[DONE]" in c for c in chunks),
            }

        # 4. Workspace + Memory + Rename + Automations
        proj = cep(tok, "projects.create", {"name": "Beta 030 Alpha"})
        out["memory_and_workspace"]["create"] = proj
        p_info = proj.get("result", {})
        pid = p_info.get("id")
        p_dir = p_info.get("work_dir") or p_info.get("folder")
        p_rev = p_info.get("revision")

        out["memory_and_workspace"]["fs_write"] = cep(tok, "fs.write", {"path": f"{p_dir}/hello.txt", "text": "hello v0.3.0\n"})
        out["memory_and_workspace"]["workspace_remember"] = cep(tok, "workspace.remember", {
            "path": p_dir, "name": "build-cmd", "fact": "Use cargo build -p cmd --release.", "source": "run143"
        })
        out["memory_and_workspace"]["fs_write_rule"] = cep(tok, "fs.write", {
            "path": f"{p_dir}/.agents/rules/style.md",
            "text": "---\ndescription: Style rule\ntrigger: model_decision\n---\nKeep functions clean.\n"
        })

        n1 = cep(tok, "notes.create", {"text": "v0.3.0 preference concise.", "scope": "global", "kind": "preference"})
        n1_id = n1.get("result", {}).get("note", {}).get("id")
        n2 = cep(tok, "notes.create", {"text": "v0.3.0 preference ultra concise.", "scope": "global", "replaces": n1_id}) if n1_id else {}
        n_tmp = cep(tok, "notes.create", {"text": "v0.3.0 temporary note.", "scope": "global"})
        nt_id = n_tmp.get("result", {}).get("note", {}).get("id")
        n_del = cep(tok, "notes.invalidate", {"id": nt_id}) if nt_id else {}
        out["memory_and_workspace"]["notes_ops"] = {"create": "result" in n1, "replace": "result" in n2, "invalidate": "result" in n_del}

        # Built-in tools journey with 4B model
        if tools_chat and pid:
            s_tools = cep(tok, "sessions.create", {"title": "r143-tools"})["result"]["id"]
            prompts = [
                ("remember", "Call the remember tool right now with text 'My favourite colour is teal' and scope 'global'."),
                ("recall", "Call the recall tool right now to search for 'teal'."),
                ("open_memory", "Call the open_memory tool right now to read project memory."),
                ("read_item", "Call the read_item tool right now to read rule 'style'."),
                ("task_update", "Call the task_update tool right now to record task 'Verify v0.3.0' as in_progress."),
                ("forget", "Call the forget tool right now to forget the note about 'teal'."),
            ]
            for tname, pr in prompts:
                r = http_req("/v1/chat/completions", {
                    "model": tools_chat, "session_id": s_tools, "project_id": pid,
                    "history": "engine", "temperature": 0, "max_tokens": 256, "think_mode": "off",
                    "messages": [{"role": "user", "content": pr}],
                }, tok, timeout=600)
                rid = r.get("id")
                rep = cep(tok, "context.report", {"chat_id": s_tools, "request_id": rid}) if rid else {}
                bound = rep.get("result", {}).get("context_report", {}).get("tools", {}).get("bound")
                out["tools_journey"].append({"target": tname, "bound": bound, "ok": "choices" in r})
            evs = cep(tok, "sessions.events", {"session_id": s_tools}).get("result", {}).get("events", [])
            msgs = cep(tok, "sessions.messages", {"session_id": s_tools}).get("result", {}).get("messages", [])
            calls = []
            for m in msgs:
                if m.get("role") == "assistant" and m.get("tool_calls"):
                    for tc in m["tool_calls"]:
                        calls.append(tc.get("function", {}).get("name") or tc.get("name"))
            out["tools_summary"] = {"session_id": s_tools, "tool_calls": calls, "event_kinds": [e.get("kind") or e.get("type") for e in evs]}

        # Rename workspace
        ren = cep(tok, "projects.update", {"id": pid, "revision": p_rev, "name": "Beta 030 Renamed"})
        new_dir = ren.get("result", {}).get("work_dir") or ren.get("result", {}).get("folder")
        out["memory_and_workspace"]["rename"] = ren
        if new_dir:
            out["memory_and_workspace"]["fs_after_rename"] = cep(tok, "fs.list", {"path": new_dir, "recursive": False})
            out["memory_and_workspace"]["mem_after_rename"] = cep(tok, "workspace.memory", {"path": new_dir})
            cep(tok, "workspace.set", {"path": new_dir})

        # Automations save -> run -> runs -> run_get
        auto_yaml = "\n".join([
            "automation: cluaiz.automation/1",
            "name: r143_smoke_auto",
            "on:",
            "  - manual: {}",
            "permissions:",
            "  methods: [notes.create]",
            "  scopes: [write]",
            "steps:",
            "  - id: s1",
            "    call: notes.create",
            "    with:",
            '      text: "r143 automation step note"',
            '      scope: "global"',
            "",
        ])
        out["automations"]["save"] = cep(tok, "automations.save", {"text": auto_yaml, "format": "yaml", "permissions_confirmed": True})
        out["automations"]["run"] = task_wait(tok, "automations.run", {"name": "r143_smoke_auto"})
        runs = cep(tok, "automations.runs", {"name": "r143_smoke_auto"})
        out["automations"]["runs"] = runs
        run_list = runs.get("result", {}).get("runs", [])
        if run_list:
            rid = run_list[0].get("run_id") or run_list[0].get("id")
            if rid:
                out["automations"]["run_get"] = cep(tok, "automations.run_get", {"run_id": rid})

        # Embeddings put_document + search
        if embed_model:
            cep(tok, "models.select", {"id": embed_model, "role": "embedding"})
            s_emb = cep(tok, "sessions.create", {"title": "r143-embed"})["result"]["id"]
            put = cep(tok, "embeddings.put_document", {
                "session_id": s_emb,
                "ref": "deploy-notes.md",
                "text": "# Port Policy\nRun 143 isolated test servers always use port 8011 and never port 8000.\n",
            })
            # Wait briefly for background indexer
            found = None
            for _ in range(20):
                sr = cep(tok, "embeddings.search", {"query": "which port do isolated test servers use", "k": 5})
                hits = sr.get("result", {}).get("hits") or sr.get("result", {}).get("results") or []
                if hits:
                    found = sr
                    break
                time.sleep(1.0)
            out["embeddings"] = {"model": embed_model, "put": put, "search": found or sr, "status": cep(tok, "embeddings.status")}

        # Speech TTS tests (Audio8 & Kokoro if installed)
        for label, match in [("kokoro", "kokoro"), ("audio8", "audio8")]:
            m_id = next((m for m in tts_ids if match in m.lower()), None)
            if m_id:
                t0 = time.time()
                body = {"model": m_id, "input": "Cluaiz zero point three beta speech check."}
                if label == "kokoro":
                    body["voice"] = "af_heart"
                sp = http_req("/v1/audio/speech", body, tok, timeout=300, raw_bytes=True)
                if "bytes" in sp:
                    wav_path = OUT / f"speech_{label}.wav"
                    wav_path.write_bytes(sp["bytes"])
                    out["speech"][label] = {
                        "model": m_id, "status": sp["status"], "bytes": len(sp["bytes"]),
                        "is_riff": sp["bytes"][:4] == b"RIFF", "seconds": round(time.time() - t0, 2)
                    }
                else:
                    out["speech"][label] = {"model": m_id, "error": sp, "seconds": round(time.time() - t0, 2)}
            else:
                out["speech"][label] = {"status": "NOT_INSTALLED"}
    finally:
        stop_server(p, lf)

    # Restart persistence check on home_core
    p2, lf2 = start_server(HOME_CORE, OUT / "core_server_restart.log")
    try:
        tok2 = token_of(HOME_CORE)
        projs = cep(tok2, "projects.list").get("result", {}).get("projects", [])
        notes = cep(tok2, "notes.list").get("result", {}).get("notes", [])
        wdir = projs[0].get("work_dir") if projs else None
        if wdir:
            cep(tok2, "workspace.set", {"path": wdir})
        autos = cep(tok2, "automations.list", {}).get("result", {}).get("automations", [])
        runs = cep(tok2, "automations.runs", {"name": "r143_smoke_auto"}).get("result", {}).get("runs", [])
        out["restart_persistence"] = {
            "projects_count": len(projs),
            "project_name": projs[0].get("name") if projs else None,
            "notes_texts": [n.get("text") for n in notes],
            "automations_count": len(autos),
            "automation_runs_count": len(runs),
        }
    finally:
        stop_server(p2, lf2)

    (OUT / "core_live.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("CORE_LIVE_DONE")


def run_db_parity():
    out = {"seed": {}, "backends": {}}
    link_cached_models(HOME_DB)
    sq_path = HOME_DB / "r143_parity.db"

    # Seed rich native data covering user/org/session/agent/project/project_memory/notes/prompts/automations/runs/activity
    p, lf = start_server(HOME_DB, OUT / "db_seed.log")
    try:
        tok = token_of(HOME_DB)
        mlist = cep(tok, "models.list").get("result", [])
        chat_ids = [m.get("id") for m in mlist if m.get("category") == "chat"]
        chat_model = next((m for m in chat_ids if "0.6b" in m.lower()), None) or (chat_ids[0] if chat_ids else None)

        s1 = cep(tok, "sessions.create", {"title": "r143-db-parity"})["result"]["id"]
        c1 = http_req("/v1/chat/completions", {
            "model": chat_model, "session_id": s1, "history": "engine",
            "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Say EXACTLY: DB_SEED_OK"}],
        }, tok, timeout=300) if chat_model else {}
        a1 = cep(tok, "agents.set", {
            "session_id": s1, "name": "db-tester",
            "description": "Parity agent", "instructions": "Be brief."
        })
        pr1 = cep(tok, "prompts.set", {"id": "tools.workspace", "text": "Work carefully inside {{folder}}."})
        proj = cep(tok, "projects.create", {"name": "DB Parity Project"})
        pid = proj.get("result", {}).get("id")
        pdir = proj.get("result", {}).get("work_dir") or proj.get("result", {}).get("folder")
        wmem = cep(tok, "workspace.remember", {"path": pdir, "name": "db-fact", "fact": "Verify all 12 kinds.", "source": "run143"}) if pdir else {}
        n1 = cep(tok, "notes.create", {"text": "Seed active note.", "scope": "global", "kind": "preference"})
        n_tmp = cep(tok, "notes.create", {"text": "Seed deleted note.", "scope": "global"})
        n_tmp_id = n_tmp.get("result", {}).get("note", {}).get("id")
        n_del = cep(tok, "notes.invalidate", {"id": n_tmp_id}) if n_tmp_id else {}
        if pdir:
            cep(tok, "workspace.set", {"path": pdir})
        auto_yaml = "\n".join([
            "automation: cluaiz.automation/1",
            "name: db_parity_auto",
            "on:",
            "  - manual: {}",
            "permissions:",
            "  methods: [notes.create]",
            "  scopes: [write]",
            "steps:",
            "  - id: s1",
            "    call: notes.create",
            "    with:",
            '      text: "auto note seeded"',
            '      scope: "global"',
            "",
        ])
        asave = cep(tok, "automations.save", {"text": auto_yaml, "format": "yaml", "permissions_confirmed": True})
        arun = task_wait(tok, "automations.run", {"name": "db_parity_auto"})

        out["seed"] = {
            "session_id": s1,
            "chat_ok": "choices" in c1,
            "agent_ok": "result" in a1,
            "prompt_ok": "result" in pr1,
            "project_id": pid,
            "workspace_mem_ok": "result" in wmem,
            "note_active_ok": "result" in n1,
            "note_del_ok": "result" in n_del,
            "auto_save_ok": "result" in asave,
            "auto_run_ok": "result" in arun and not arun.get("error"),
        }
    finally:
        stop_server(p, lf)

    stores = [
        ("sqlite", {"kind": "sql", "name": "sq_live", "url": f"sqlite://{sq_path}"}),
        ("postgres", {"kind": "sql", "name": "pg_live", "url": "postgres://postgres:<DB_PASS>@127.0.0.1:15432/cluaiz_live"}),
        ("mysql", {"kind": "sql", "name": "my_live", "url": "mysql://root:<DB_PASS>@127.0.0.1:13306/cluaiz_live"}),
        ("mongodb", {"kind": "document", "name": "mg_live", "url": "mongodb://127.0.0.1:37017", "database": "cluaiz_live"}),
    ]

    for label, store_cfg in stores:
        sname = store_cfg["name"]
        rec = {}
        p, lf = start_server(HOME_DB, OUT / f"db_{label}_1.log")
        try:
            tok = token_of(HOME_DB)
            rec["set_store"] = cep(tok, "storage.set_store", store_cfg)
            rec["test_store"] = cep(tok, "storage.test_store", {"name": sname})
            rec["copy_to_db"] = task_wait(tok, "storage.copy", {"from": "files", "to": sname})
            rec["switch_to_db"] = task_wait(tok, "storage.switch_primary", {"to": sname})
        finally:
            stop_server(p, lf)

        # Restart with DB as primary
        p2, lf2 = start_server(HOME_DB, OUT / f"db_{label}_2_restart.log")
        try:
            tok2 = token_of(HOME_DB)
            msgs = cep(tok2, "sessions.messages", {"session_id": s1}).get("result", {}).get("messages", [])
            notes = cep(tok2, "notes.list").get("result", {}).get("notes", [])
            projs = cep(tok2, "projects.list").get("result", {}).get("projects", [])
            agents = cep(tok2, "agents.list", {"session_id": s1}).get("result", {}).get("agents", [])
            pr_get = cep(tok2, "prompts.get", {"id": "tools.workspace"}).get("result", {})
            wdir = projs[0].get("work_dir") if projs else None
            wmem_db = cep(tok2, "workspace.memory", {"path": wdir}).get("result", {}) if wdir else {}
            if wdir:
                cep(tok2, "workspace.set", {"path": wdir})
            autos = cep(tok2, "automations.list", {}).get("result", {}).get("automations", [])
            aruns = cep(tok2, "automations.runs", {"name": "db_parity_auto"}).get("result", {}).get("runs", [])
            rec["on_db_after_restart"] = {
                "msgs_count": len(msgs),
                "notes_count": len(notes),
                "notes_texts": [n.get("text") for n in notes],
                "projects_count": len(projs),
                "agents_count": len(agents),
                "prompt_text": pr_get.get("text"),
                "workspace_facts_count": len(wmem_db.get("facts", wmem_db.get("entries", []))) if isinstance(wmem_db, dict) else 0,
                "automations_count": len(autos),
                "automation_runs_count": len(aruns),
            }
            # Modify while DB is primary, copy back, switch back
            n_on_db = cep(tok2, "notes.create", {"text": f"Note added on {label} primary", "scope": "global"})
            rec["note_created_on_db"] = "result" in n_on_db
            rec["sync_status"] = cep(tok2, "storage.sync_status", {})
            rec["sync_now"] = cep(tok2, "storage.sync_now", {})
            rec["copy_db_to_files"] = task_wait(tok2, "storage.copy", {"from": sname, "to": "files"})
            rec["switch_to_files"] = task_wait(tok2, "storage.switch_primary", {"to": "files"})
        finally:
            stop_server(p2, lf2)

        # Restart with files primary again to verify round-trip
        p3, lf3 = start_server(HOME_DB, OUT / f"db_{label}_3_files.log")
        try:
            tok3 = token_of(HOME_DB)
            notes_f = cep(tok3, "notes.list").get("result", {}).get("notes", [])
            rec["roundtrip_note_present_on_files"] = any(f"Note added on {label} primary" in (n.get("text") or "") for n in notes_f)
        finally:
            stop_server(p3, lf3)

        out["backends"][label] = rec

    (OUT / "db_live_parity.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("DB_PARITY_DONE")


def run_tts_on_chat_crash_repro():
    """Reproduce v0.3.0 crash when an ONNX TTS model id is sent to /v1/chat/completions."""
    home = HOME_CORE
    p, lf = start_server(home, OUT / "crash_repro_server.log")
    res = {}
    try:
        tok = token_of(home)
        resp = http_req("/v1/chat/completions", {
            "model": "audio8-tts-preview-0.6b-onnx-int4",
            "max_tokens": 8,
            "messages": [{"role": "user", "content": "hi"}],
        }, tok, timeout=30)
        time.sleep(1.0)
        res = {"response": resp, "server_alive_after": p.poll() is None, "exit_code": p.poll()}
    finally:
        stop_server(p, lf)
    (OUT / "crash_repro.json").write_text(json.dumps(res, indent=2), encoding="utf-8")
    print("CRASH_REPRO_DONE", res)


if __name__ == "__main__":
    run_core_suite()
    run_db_parity()
    run_tts_on_chat_crash_repro()
    print("R143_CPU_LIVE_ALL_DONE")
