"""Exercise whole-store CEP copies in a disposable home on port 8011."""
import json, os, socket, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path("test/cep").resolve()))
from journeys import Client

exe = Path("target/debug/cluaiz.exe").resolve(strict=True)
with tempfile.TemporaryDirectory(prefix="engine-copy-") as folder:
    home = Path(folder).resolve()
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 8011))
    env = dict(os.environ, CLUAIZ_HOME=str(home), CLUAIZ_HOST="127.0.0.1", CLUAIZ_PORT="8011")
    proc = subprocess.Popen([exe, "serve"], cwd=home, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            assert proc.poll() is None, proc.returncode
            try:
                client = Client(8011, (home/"session.token").read_text().strip())
                if "result" in client.cep("rpc.discover"):
                    break
            except (OSError, ConnectionError):
                pass
            time.sleep(0.5)
        else:
            raise RuntimeError("Engine did not start")
        def call(method, **params):
            reply = client.cep(method, **params)
            if "error" in reply:
                raise RuntimeError(method,reply["error"]["code"],reply["error"]["message"].replace(str(home),"<home>"))
            result = reply["result"]
            if "task" in result:
                return call("tasks.result",task_id=result["task"]["task_id"],wait_ms=60000)
            return result

        def transfer(method, **params):
            result = call(method, **params)
            if method == "storage.switch_primary":
                assert result["switched"] and result["to"] == params["to"]
                assert call("storage.session_config")["default"]["primary"] == params["to"]
                result = result["copy"]
            counts = result["records"]["copied"]
            print(method,params["to"],counts,"not_copied",result["records"]["not_copied"],flush=True)
            assert result["failed"] == [] and result["records"]["not_copied"] == []
            assert len(counts) == 12
            for kind in ["user","org","org_rules","agent","note_sequence","project", "project_memory", "automation", "automation_run", "prompt", "note", "activity"]:
                assert counts[kind] >= 1, kind

        call("storage.set_store", name="local-db", kind="sql", url="sqlite:"+(home/"copy.db").as_posix())
        org = call("users.me")["working_org"]
        call("orgs.update",org_id=org,rules="Test isolated storage.")
        call("agents.set",session_id=call("sessions.create",title="Copy test")["id"],name="copyagent",description="Fixture",instructions="Say hello.")
        project = call("projects.create", name="Test copy")
        call("projects.open", id=project["id"])
        assert Path(call("workspace.get")["path"]).resolve().is_relative_to(home)
        call("workspace.remember",name="copy-fact",fact="Only the isolated fixture uses this name.")
        call("automations.save",text="automation: cluaiz.automation/1\nname: hello\nsteps:\n  - set: { greeting: hi }\n",format="yaml")
        call("automations.disable",name="hello")
        assert "project_fact" in call("notes.create",text="Storage copy fixture")
        call("notes.create",text="Global copy fixture",scope="global")
        call("prompts.set",id="tools.hint",text="First instruction")
        # Reproduce a pre-fix activity line without a session, user or organisation.
        day = home/"memory/activity/2026-12/2026-12-10.jsonl"
        day.parent.mkdir(parents=True,exist_ok=True)
        with day.open("a",encoding="utf8") as stream:
            print(json.dumps(dict(id="older-chat",kind="model_call",ts="2026-12-10T00:00:00Z")),file=stream)
        transfer("storage.copy", **{"from":"files","to":"local-db"})
        transfer("storage.switch_primary",to="local-db")
        call("prompts.set",id="tools.hint",text="Edited instruction")
        assert call("prompts.get",id="tools.hint")["prompt"]["text"]=="Edited instruction"
        transfer("storage.copy", **{"from":"local-db","to":"files"})
        transfer("storage.switch_primary",to="files")
        assert call("prompts.get",id="tools.hint")["prompt"]["text"]=="Edited instruction"
        assert not call("automations.get",name="hello")["automation"]["enabled"]
        assert any(f["name"]=="copy-fact" for f in call("workspace.memory")["facts"])
        assert not call("prompts.reset",id="tools.hint")["prompt"]["overridden"]
        print("PASS: 4 transfers and native readback")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=30)
