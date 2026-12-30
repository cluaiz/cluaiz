#!/usr/bin/env python3
"""A home saved by a released Engine, opened by the Engine of today.

    python saved_home.py check <cluaiz>            opens every saved home beside this file (a copy of it) and compares
    python saved_home.py make <cluaiz> <store>     once per release: fills a new home and saves it; store: files or sqlite

Made-up people and texts, port 8011, a home of its own; the model is a small server in this script. Exit 0 when nothing
is missing. The keys in the saved files open only these homes.
"""
import base64, http.server, json, os, shutil, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request, zipfile
from pathlib import Path

HERE, PORT, MODEL_PORT = Path(__file__).resolve().parent, 8011, 8019
HOME = Path("/tmp/cluaiz-saved-home")
LEFT_OUT = {"models", "logs", "runtimes", "cache", "session.token", "THIRD_PARTY_LICENSES.txt", "cep-audit.jsonl", "config/hardware_profile.json"}
SECTIONS = ("context", "serving", "agents", "kv", "delete")
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
AUTOMATION = "automation: cluaiz.automation/1\nname: {}\nsteps:\n  - set: {{ greeting: hi }}\n"
MOVING = {"updated", "updated_at", "last_used_at", "last_opened", "expired", "free_bytes", "next_run"}  # change by reading, unpacking or with time


class Model(http.server.BaseHTTPRequestHandler):
    """A cloud model that says "Noted." to everything"""
    def log_message(self, *_): pass
    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length", 0)))
        part = lambda delta, why, **more: f"data: {json.dumps({'choices': [{'index': 0, 'delta': delta, 'finish_reason': why}], **more})}\n\n"
        usage = {"prompt_tokens": 7, "completion_tokens": 2, "total_tokens": 9}
        body = (part({"role": "assistant", "content": "Noted."}, None) + part({}, "stop", usage=usage) + "data: [DONE]\n\n").encode()
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.send_header("content-length", str(len(body)))
        self.end_headers(); self.wfile.write(body)


class Engine:
    """The program on a home; `with` stops it"""
    def __init__(self, program, home):
        self.home = Path(home)
        env = {**os.environ, "CLUAIZ_HOME": str(home), "CLUAIZ_PORT": str(PORT), "CLUAIZ_NONINTERACTIVE": "1", "NO_COLOR": "1"}
        self.log = tempfile.TemporaryFile()
        self.run = subprocess.Popen([os.path.abspath(program), "serve"], stdout=self.log, stderr=subprocess.STDOUT, env=env, cwd=home)

    def __enter__(self):
        for _ in range(120):
            try:
                if self.run.poll() is None and self.http("/health")[0] == 200:
                    self.owner = (self.home / "session.token").read_text().strip()
                    return self
            except OSError: pass
            if self.run.poll() is not None: break
            time.sleep(0.5)
        self.log.seek(0); text = self.log.read().decode(errors="replace")[-3000:]; self.__exit__()
        raise SystemExit(f"the Engine did not start:\n{text}")

    def __exit__(self, *_):
        self.run.terminate(); self.run.wait(60)

    def http(self, path, body=None, key=None):
        head = {"content-type": "application/json", **({"authorization": f"Bearer {key}"} if key else {})}
        ask = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", None if body is None else json.dumps(body).encode(), head)
        try:
            with urllib.request.urlopen(ask, timeout=60) as answer: return answer.status, answer.read()
        except urllib.error.HTTPError as error: return error.code, error.read()

    def cep(self, method, params=None, key=None):
        """The result, or `{"refused": type}`"""
        status, raw = self.http("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, key or self.owner)
        reply = json.loads(raw) if raw.startswith(b"{") else {"error": {"data": {"type": status}}}
        return reply["result"] if "result" in reply else {"refused": (reply["error"].get("data") or {}).get("type", reply["error"].get("code"))}

    def do(self, method, key=None, /, **params):
        result = self.cep(method, params, key)
        if isinstance(result, dict) and "refused" in result: raise SystemExit(f"{method}: {result}")
        return result

    def say(self, chat, text, key=None):
        status, raw = self.http("/v1/chat/completions", {"model": "mock/writer", "session_id": chat, "messages": [{"role": "user", "content": text}]}, key or self.owner)
        if status != 200: raise SystemExit(f"chat: {status} {raw[:300]}")


def fill(engine, store):
    """One of every kind of saved thing; the keys of the people"""
    do = engine.do
    if store == "sqlite":
        do("storage.set_store", name="db", kind="sql", url="sqlite:" + (engine.home / "saved.db").as_posix())
        do("storage.set_rule", level="default", rule={"primary": "db"})
    do("providers.set", name="mock", base_url=f"http://127.0.0.1:{MODEL_PORT}/v1", api_key="made-up", models={"writer": {}})
    do("config.set", section="context", patch={"cross_chat": "ask"}); do("config.set", section="serving", patch={"slots": 3})
    do("prompts.set", id="tools.workspace", text="Work only inside {{folder}}. Made up.")
    keys = {name: do("tokens.create", name=name, scopes=["read", "write", "exec"])["token"] for name in ("ann", "bob")}
    keys["reader"] = do("tokens.create", name="reader", scopes=["read"])["token"]
    people = {name: do("users.me", keys[name])["user"]["id"] for name in keys}
    team = do("orgs.create", name="Harbour team")["id"]; do("orgs.add_member", org_id=team, user_id=people["ann"], role="member")
    for who, key in (("owner", None), ("ann", keys["ann"]), ("bob", keys["bob"])):
        project = do("projects.create", key, name=f"Project of {who}")["id"]
        chat = do("sessions.create", key, title=f"Chat of {who}", project_id=project)["id"]
        engine.say(chat, f"The code of {who} is HARBOUR-{len(who)}.", key)
        for scope in ("global", "chat"):
            do("notes.create", key, text=f"{who} drinks tea, {scope}", scope=scope, kind="fact", **({"chat_id": chat} if scope == "chat" else {}))
        page = do("artifacts.save", key, session_id=chat, key="m1:0", title=f"Page of {who}", type="document", extension="md", text="# One\n")["artifact"]["id"]
        do("artifacts.save", key, id=page, session_id=chat, key="m1:0", title=f"Page of {who}", type="document", extension="md", text="# Two\n")
        do("artifacts.update", key, id=page, starred=True)
        do("artifacts.save", key, session_id=chat, key="m1:1", title=f"Picture of {who}", type="picture", extension="png", data_base64=PNG)
        do("sessions.put_blob", key, session_id=chat, base64=base64.b64encode(b"a file").decode())
        do("embeddings.put_document", key, session_id=chat, ref="handbook.txt", text="Twenty days of leave a year.")
    do("agents.set", session_id=chat_of(engine, "owner"), name="raman", description="Helper", instructions="Answer short.")
    shared = do("sessions.create", title="Shared chat", org_id=team, share="org")["id"]
    engine.say(shared, "The meeting is at nine."); engine.say(shared, "I bring the plan.", keys["ann"])
    for name, project in (("personal-check", {}), ("project-check", {"project": project_of(engine, "owner")})):
        do("automations.save", text=AUTOMATION.format(name), format="yaml", permissions_confirmed=True, **project)
        run = do("automations.run", name=name, permissions_confirmed=True, **project)["run_id"]
        for _ in range(60):
            if do("automations.run_get", run_id=run)["run"]["status"] == "succeeded": break
            time.sleep(0.25)
        else: raise SystemExit(f"the run of {name} did not end well")
    do("workspace.remember", name="test-command", fact="The tests run with npm run check.", source="Made up")
    time.sleep(3)  # what is saved in the background
    return keys


def named(rows, title): return next(row["id"] for row in rows if row.get("title", row.get("name")) == title)
def chat_of(engine, who): return named(engine.do("sessions.list")["sessions"], f"Chat of {who}")
def project_of(engine, who): return named(engine.do("projects.list")["projects"], f"Project of {who}")


def look(engine, keys, ids=None):
    """What each person sees; `ids` are the things every person is asked for, also those of others"""
    lists = {"sessions.list": "sessions", "projects.list": "projects", "artifacts.list": "artifacts", "notes.list": "notes"}
    people = {"owner": None, **keys}
    seen = {who: {method: engine.cep(method, {}, key) for method in ("users.me", "orgs.list", "automations.list", "automations.runs", *lists)} for who, key in people.items()}
    ids = ids or {method: sorted({row["id"] for who in seen for row in seen[who][method].get(field, [])}) for method, field in lists.items()} | {"day": [time.strftime("%Y-%m-%d", time.gmtime())]}
    for who, key in people.items():
        for chat in ids["sessions.list"]:
            for method in ("header", "messages", "events", "files"): seen[who][f"{method} {chat}"] = engine.cep(f"sessions.{method}", {"session_id": chat}, key)
        for project in ids["projects.list"]:
            seen[who][f"project {project}"] = engine.cep("projects.get", {"id": project}, key)
            seen[who][f"automations {project}"] = engine.cep("automations.list", {"project": project}, key)
        for item in ids["artifacts.list"]:
            for version in (1, 2): seen[who][f"artifact {item} {version}"] = engine.cep("artifacts.get", {"id": item, "version": version, "content": True}, key)
    owner = seen["owner"]
    owner |= {f"config {section}": engine.cep("config.get", {"section": section}) for section in SECTIONS}
    owner |= {method: engine.cep(method) for method in ("users.list", "providers.list", "tokens.list", "workspace.memory", "projects.groups")}
    owner |= {"prompt": engine.cep("prompts.get", {"id": "tools.workspace"}), "unreadable": engine.cep("system.info").get("unreadable"),
              "usage": engine.cep("usage.get", {"from": ids["day"][0], "to": ids["day"][0]}), "agents": engine.cep("agents.list", {"session_id": chat_of(engine, "owner")})}
    homes = sorted({str(engine.home), engine.home.as_posix(), json.dumps(str(engine.home))[1:-1]}, key=len, reverse=True)
    text = json.dumps(seen)
    for home in homes: text = text.replace(json.dumps(home)[1:-1], "<home>")
    return ids, json.loads(text.replace("\\\\", "/"))


def missing(old, new, path=""):
    """What was there and is not, or is another; new fields are fine"""
    if isinstance(old, dict) and isinstance(new, dict):
        return [line for key, value in old.items() if key not in MOVING for line in (missing(value, new[key], f"{path}/{key}") if key in new else [f"{path}/{key} is gone"])]
    if isinstance(old, list) and isinstance(new, list):
        if len(old) != len(new): return [f"{path}: {len(old)} before, {len(new)} now"]
        return [line for n, (a, b) in enumerate(zip(old, new)) for line in missing(a, b, f"{path}[{n}]")]
    return [] if old == new else [f"{path}: {json.dumps(old)[:150]} before, {json.dumps(new)[:150]} now"]


def new_home():
    """Projects and automations are kept by their folder, so a saved home is always opened in the one it was made in"""
    HOME.mkdir(); return HOME


def make(program, store):
    home = new_home()
    with Engine(program, home) as engine:
        version = json.loads(engine.http("/health")[1]).get("version") or engine.do("system.info")["version"]
        target = HERE / f"{version}-{store}"
        if target.with_suffix(".zip").exists() or Path(f"{target}.zip").exists(): raise SystemExit(f"{target.name} is there: a saved home is never written again")
        keys = fill(engine, store)
    with Engine(program, home) as engine: ids, seen = look(engine, keys)
    refused = [method for method, answer in seen["owner"].items() if " " not in method and "refused" in (answer or {})]
    if refused: raise SystemExit(f"the owner was refused: {refused}")
    with zipfile.ZipFile(f"{target}.zip", "w", zipfile.ZIP_DEFLATED) as out:
        for file in sorted(home.rglob("*")):
            name = file.relative_to(home).as_posix()
            if file.is_file() and not {name, name.split("/")[0]} & LEFT_OUT and file.suffix != ".log": out.write(file, name)
    Path(f"{target}.json").write_text(json.dumps({"keys": keys, "ids": ids, "seen": seen}, indent=1, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    shutil.rmtree(home); print(f"{target.name}: {', '.join(f'{len(v)} {k}' for k, v in ids.items())}")


def check(program):
    bad = 0; saved = sorted(HERE.glob("*.zip"))
    for file in saved:
        was = json.loads(Path(str(file)[:-4] + ".json").read_text(encoding="utf-8")); home = new_home()
        with zipfile.ZipFile(file) as packed: packed.extractall(home)
        for turn in ("first start", "second start"):
            with Engine(program, home) as engine: lines = missing(was["seen"], look(engine, was["keys"], was["ids"])[1])
            print(f"{file.stem}, {turn}: {'the same' if not lines else f'{len(lines)} differences'}"); print("\n".join(lines[:40]), end="\n" if lines else "")
            bad += len(lines)
        shutil.rmtree(home)
    return 1 if bad or not saved else 0


if __name__ == "__main__":
    threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", MODEL_PORT), Model).serve_forever, daemon=True).start()
    if sys.argv[1:2] == ["make"] and len(sys.argv) == 4: make(sys.argv[2], sys.argv[3])
    elif sys.argv[1:2] == ["check"] and len(sys.argv) == 3: sys.exit(check(sys.argv[2]))
    else: sys.exit(__doc__)
