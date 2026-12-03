"""Automations in projects, runs as sessions (isolated home, port 8011).
Saves an automation into a project, runs it, checks the run is a session, waits on a wait step,
restarts the server (by the caller), and checks the run goes on. Phase given as argv[1]."""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check, task  # noqa: E402

PROJECT = os.environ["AUTO_PROJECT"]
phase = sys.argv[1]
STATE = os.path.join(HOME, "auto_state.json")

if phase == "before":
    cep("workspace.set", {"path": PROJECT})
    text = ("automation: cluaiz.automation/1\nname: hello\ndescription: says hi\n"
            "inputs:\n  who: { type: string, default: world }\n"
            "outputs:\n  said: ${{ vars.greeting }}\n"
            "steps:\n  - set: { greeting: 'hi ${{ inputs.who }} from ${{ run.automation }}' }\n")
    saved = cep("automations.save", {"text": text, "format": "yaml"})
    path = os.path.join(PROJECT, ".agents", "automations", "hello.yaml")
    check("saved in the project's .agents/automations", os.path.isfile(path), saved)
    check("no user-level flows folder", not os.path.exists(os.path.join(HOME, "flows")))
    listed = cep("automations.list", {})
    check("listed", [a["name"] for a in listed["automations"]] == ["hello"], listed)
    old = cep("flows.list", {}, raw=True)
    check("old method name is gone", "error" in old, old)
    started = cep("automations.run", {"name": "hello", "inputs": {"who": "Sam"}})
    run_id = started["run_id"]
    for _ in range(50):
        got = cep("automations.run_get", {"run_id": run_id})
        if got["run"]["status"] in ("succeeded", "failed"):
            break
        time.sleep(0.2)
    print("run:", json.dumps(got["run"])[:400])
    check("run succeeded with its output", got["run"]["status"] == "succeeded" and got["run"]["outputs"]["said"] == "hi Sam from hello", got["run"])
    check("run record names automation and project (plain path)", got["run"]["automation"] == "hello" and not got["run"]["project"].startswith("\\?"), got["run"]["project"])
    sessions = os.path.join(HOME, "memory", "sessions")
    autos = [d for d in os.listdir(sessions) if d.startswith("auto_")]
    check("one automation session", len(autos) == 1, autos)
    run_dir = os.path.join(sessions, autos[0], "runs", run_id)
    files = sorted(os.listdir(run_dir))
    print("run folder:", files)
    check("run is a session folder (session.json + events)", "session.json" in files and any(f.startswith("events") for f in files) and "journal.jsonl" not in files, files)
    header = json.load(open(os.path.join(run_dir, "session.json")))
    check("run session header: kind run, parent, automation, run record", header.get("kind") == "run" and header.get("parent") == autos[0] and header.get("automation") == "hello" and header["run"]["status"] == "succeeded", header)
    ev = cep("sessions.events", {"session_id": f"{autos[0]}/runs/{run_id}"})
    kinds = [e["kind"] for e in ev["events"]]
    check("run events readable as a session", kinds[0] == "run_created" and "step_finished" in kinds, kinds)
    # A run stopped in a wait step, to go on after a restart
    wait = ("automation: cluaiz.automation/1\nname: pause\nsteps:\n  - id: first\n    set: { a: 1 }\n"
            "  - id: pause\n    wait: { for: 60s }\n  - id: last\n    set: { done: true }\noutputs:\n  done: ${{ vars.done }}\n")
    cep("automations.save", {"text": wait, "format": "yaml"})
    paused = cep("automations.run", {"name": "pause"})["run_id"]
    time.sleep(2)
    st = cep("automations.run_get", {"run_id": paused})["run"]["status"]
    check("second run waits", st == "waiting", st)
    # An automation of another project with a startup trigger: it must fire after a restart even
    # though that project is not the current one
    other = PROJECT + "-two"
    os.makedirs(other, exist_ok=True)
    cep("workspace.set", {"path": other})
    boot = "automation: cluaiz.automation/1\nname: boot\non:\n  - startup: {}\nsteps:\n  - set: { up: true }\n"
    cep("automations.save", {"text": boot, "format": "yaml"})
    cep("workspace.set", {"path": PROJECT})
    json.dump({"paused": paused}, open(STATE, "w"))
    print("BEFORE DONE, failed:", check.failed)
else:
    cep("workspace.set", {"path": PROJECT})
    paused = json.load(open(STATE))["paused"]
    for _ in range(240):
        got = cep("automations.run_get", {"run_id": paused})
        if got["run"]["status"] in ("succeeded", "failed"):
            break
        time.sleep(0.5)
    print("after restart:", json.dumps(got["run"])[:300])
    check("waiting run went on after the restart and finished", got["run"]["status"] == "succeeded" and got["run"]["attempt"] >= 1 and got["run"]["outputs"]["done"] is True, got["run"])
    boot_runs = cep("automations.runs", {"name": "boot"})["runs"]
    check("startup trigger of another project fired after the restart", any(r["trigger"]["kind"] == "startup" and r["status"] == "succeeded" for r in boot_runs), boot_runs)
    removed = cep("automations.remove", {"name": "hello"})
    check("remove takes its runs", removed["runs_removed"] == 1, removed)
    print("AFTER DONE, failed:", check.failed)
