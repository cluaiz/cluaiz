"""One-off move of a Cluaiz home from `flows/` to automations in a project, with runs as sessions.

    python move_flows_to_automations.py <cluaiz home> <project folder> [--apply]

Without --apply it only prints what it would do. With --apply it first copies `<home>/flows` to
`<home>-flows-backup-<time>` (next to the home), then:

- `<home>/flows/<name>.flow.yaml|json` -> `<project>/.agents/automations/<name>.yaml|json`, the
  format line `flow: cluaiz.flow/1` written as `automation: cluaiz.automation/1`;
- `flows/state/user/<name>/flow.json` (and previous, idempotency, triggers, dedupe) ->
  `memory/sessions/auto_<key>_<name>/state/` (`flow.json` becomes `settings.json`, with `project`), with the
  automation's session header (kind `automation`);
- `flows/runs/<name>/<run_id>/` -> the session `auto_<key>_<name>/runs/<run_id>`: `session.json`
  (kind `run`, the run record with `automation`, `project`, `hash`, `folder`), `events.jsonl` (the
  journal's lines as session events; `run_created` holds the automation and the whole trigger),
  `files/` and `hook.token` copied;
- `<home>/flows` is removed.

`<key>` is the first 8 hex characters of sha256 of the project folder written with `/`, lower case
(`cluaiz_automation::journal::scope_key`). The Engine must be stopped while this runs.
"""
import hashlib
import json
import os
import re
import shutil
import sys
import time
import uuid

home, project = sys.argv[1], sys.argv[2]
apply = "--apply" in sys.argv
flows = os.path.join(home, "flows")
sessions = os.path.join(home, "memory", "sessions")
target = os.path.join(project, ".agents", "automations")
key = hashlib.sha256(project.replace("\\", "/").rstrip("/").lower().encode()).hexdigest()[:8]
OWNER, ORG = "u_owner", "org_u_owner"
report = {"automations": [], "runs": 0, "events": 0}


def say(*parts):
    print(("" if apply else "[dry run] ") + " ".join(str(p) for p in parts))


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(value, f, indent=2, ensure_ascii=False)


def renamed(definition):
    """The automation as the Engine reads it now: the format key `automation`"""
    if isinstance(definition, dict) and "flow" in definition:
        definition = {("automation" if k == "flow" else k): (v.replace("cluaiz.flow/", "cluaiz.automation/") if k == "flow" else v) for k, v in definition.items()}
    return definition


if not os.path.isdir(flows):
    sys.exit(f"there is no {flows}")
if apply:
    backup = home.rstrip("\\/") + "-flows-backup-" + time.strftime("%Y%m%d-%H%M%S")
    shutil.copytree(flows, backup)
    print("backup:", backup)

for entry in sorted(os.listdir(flows)):
    m = re.match(r"^(.+)\.flow\.(yaml|yml|json)$", entry)
    if not m:
        continue
    name, ext = m.group(1), m.group(2)
    text = open(os.path.join(flows, entry), encoding="utf-8").read()
    if ext == "json":
        text = json.dumps(renamed(json.loads(text)), indent=2, ensure_ascii=False) + "\n"
    else:
        text = re.sub(r"^flow:\s*cluaiz\.flow/1\s*$", "automation: cluaiz.automation/1", text, count=1, flags=re.M)
    dest = os.path.join(target, f"{name}.{ext}")
    say("automation", entry, "->", dest)
    auto_id = f"auto_{key}_{name}"
    auto_dir = os.path.join(sessions, auto_id)
    state_from = os.path.join(flows, "state", "user", name)
    if apply:
        os.makedirs(target, exist_ok=True)
        with open(dest, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        now = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
        write_json(os.path.join(auto_dir, "session.json"), {"id": auto_id, "title": name, "created": now, "updated": now, "last_seq": 0, "org_id": ORG, "owner": OWNER, "kind": "automation", "automation": name})
        if os.path.isdir(state_from):
            os.makedirs(os.path.join(auto_dir, "state"), exist_ok=True)
            for f in os.listdir(state_from):
                if f == "flow.json":
                    settings = json.load(open(os.path.join(state_from, f), encoding="utf-8"))
                    settings["project"] = project
                    write_json(os.path.join(auto_dir, "state", "settings.json"), settings)
                else:
                    shutil.copy2(os.path.join(state_from, f), os.path.join(auto_dir, "state", f))
    report["automations"].append(name)

    runs_from = os.path.join(flows, "runs", name)
    for run_id in sorted(os.listdir(runs_from)) if os.path.isdir(runs_from) else []:
        src = os.path.join(runs_from, run_id)
        record = json.load(open(os.path.join(src, "run.json"), encoding="utf-8"))
        record["automation"] = record.pop("flow")
        record["project"] = project
        record.pop("scope", None)
        record["hash"] = record.pop("flow_hash", "")
        record.pop("flow_dir", None)
        record["folder"] = target
        definition = renamed(json.load(open(os.path.join(src, "flow.json"), encoding="utf-8"))) if os.path.exists(os.path.join(src, "flow.json")) else None
        trigger = json.load(open(os.path.join(src, "trigger.json"), encoding="utf-8")) if os.path.exists(os.path.join(src, "trigger.json")) else record.get("trigger")
        sid = f"{auto_id}/runs/{run_id}"
        lines = []
        for n, line in enumerate(open(os.path.join(src, "journal.jsonl"), encoding="utf-8").read().splitlines(), 1):
            try:
                old = json.loads(line)
            except ValueError:
                continue  # a line cut short by a crash
            data = dict(old.get("data") or {})
            if old.get("event") == "run_created":
                data["trigger"] = trigger
                data["automation"] = definition
            event = {"v": 1, "id": "ev_" + uuid.uuid4().hex, "session": sid, "seq": len(lines) + 1, "ts": old.get("at"), "kind": old.get("event")}
            event.update({k: v for k, v in data.items() if k not in event})
            lines.append(event)
        header = {"id": sid, "title": f"{name} run", "created": record.get("created_at"), "updated": lines[-1]["ts"] if lines else record.get("created_at"),
                  "last_seq": len(lines), "org_id": ORG, "owner": OWNER, "kind": "run", "parent": auto_id, "automation": name, "run": record}
        say("  run", run_id, f"{len(lines)} events", "->", sid)
        report["runs"] += 1
        report["events"] += len(lines)
        if apply:
            dest_dir = os.path.join(sessions, auto_id, "runs", run_id)
            os.makedirs(dest_dir, exist_ok=True)
            write_json(os.path.join(dest_dir, "session.json"), header)
            with open(os.path.join(dest_dir, "events.jsonl"), "w", encoding="utf-8", newline="\n") as f:
                for event in lines:
                    f.write(json.dumps(event, ensure_ascii=False, separators=(",", ":")) + "\n")
            if os.path.isdir(os.path.join(src, "files")):
                shutil.copytree(os.path.join(src, "files"), os.path.join(dest_dir, "files"), dirs_exist_ok=True)
            if os.path.exists(os.path.join(src, "hook.token")):
                shutil.copy2(os.path.join(src, "hook.token"), os.path.join(dest_dir, "hook.token"))

if apply:
    shutil.rmtree(flows)
    print("removed", flows)
print(json.dumps(report))
