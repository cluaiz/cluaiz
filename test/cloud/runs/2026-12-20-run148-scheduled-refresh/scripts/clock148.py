if not __debug__:
    raise RuntimeError("Run with Python assertions enabled")
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.request

base = Path.cwd()
logs = base / "logs148" / sys.argv[1]
logs.mkdir()
home = base / ("home148-" + sys.argv[1])
home.mkdir()
binary = Path(sys.argv[2]).resolve()
env = dict(PATH="/usr/bin:/bin", HOME=str(home), CLUAIZ_HOME=str(home), CLUAIZ_PORT="8011")
url = "http://localhost:8011"
name = "page-refresh"
token = ""

def save(key, data):
    text = json.dumps(data, indent=2).replace(str(home), "<home>")
    assert not token or token not in text
    (logs / (key + ".json")).write_text(text + "\n")

def cep(method, **params):
    body = json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)).encode()
    req = urllib.request.Request(url + "/v1/cep", body,
        {"Content-Type":"application/json", "Authorization":"Bearer " + token})
    with urllib.request.urlopen(req, timeout=30) as answer:
        reply = json.load(answer)
    if "error" in reply:
        save("failure",reply["error"])
        raise RuntimeError(method + " " + str(reply["error"].get("message"))[:180])
    return reply["result"]

def snapshot(paths):
    return {str(i):[p.stat().st_mtime_ns,hashlib.sha256(p.read_bytes()).hexdigest()] for i,p in enumerate(paths)}

def run():
    global token
    for _ in range(90):
        assert proc.poll() is None, "server exited"
        try:
            with urllib.request.urlopen(url+"/health",timeout=1) as response:
                token = (home/"session.token").read_text().strip()
                break
        except OSError:
            time.sleep(.3)
    assert token and proc.poll() is None
    pages = json.loads((logs.parent/"pages.json").read_text())
    assert len(pages)==104
    paths=[]
    for row in pages:
        rel = "pages148/" + str(row["id"]) + ".json"
        result = cep("fs.write",path=rel,text=json.dumps(row["old"]))
        path = Path(result["path"]).resolve()
        assert path.is_relative_to(home) and path.is_file(), result
        paths.append(path)
    folder = str(paths[0].parent)
    before = snapshot(paths)
    save("before",before)
    start = (dt.datetime.now(dt.timezone.utc)+dt.timedelta(seconds=12)).isoformat(timespec="seconds")
    target = folder+"/${{ page.id }}.json"
    fresh = "page.reply"
    ok = {"all":[{"eq":[{"var":fresh+".status"},"success"]},
                 {"eq":[{"var":fresh+".http_status"},200]},
                 {"eq":[{"var":fresh+".truncated"},False]},
                 {"ne":[{"var":fresh+".content"},{"var":"page.old.content"}]}]}
    write = {"id":"replace","when":ok,"call":"fs.write",
             "with":{"path":target,"text":{"expr":{"to_json":{"var":fresh}}}}}
    flow={"automation":"cluaiz.automation/1","name":name,
          "on":[{"every":"1m","starting":start}],"concurrency":"skip",
          "permissions":{"methods":["fs.write"],"folders":[folder],"scopes":["write"]},
          "steps":[{"id":"pages","each":pages,"as":"page","do":[write]}]}
    save("flow",flow)
    validated=cep("automations.validate",automation=flow)
    save("validation",validated)
    saved=cep("automations.save",automation=flow,permissions_confirmed=True,enable=True)
    save("saved",saved)
    print("saved", saved.get("status"),start,flush=True)
    for _ in range(90):
        runs=cep("automations.runs",name=name)["runs"]
        if runs and runs[0]["status"] not in ("running","queued","pending","starting"):
            break
        time.sleep(1)
    save("runs",runs)
    save("disabled",cep("automations.disable",name=name))
    assert len(runs)==1, len(runs)
    record=runs[0]
    print(record["status"],record.get("trigger"),str(record.get("error"))[:240])
    assert record["status"]=="succeeded" and record["trigger"]["kind"]=="every"
    after=snapshot(paths)
    save("after",after)
    written=[int(i) for i in before if before[i][0]!=after[i][0]]
    changed=[int(i) for i in before if before[i][1]!=after[i][1]]
    print("writes",written,"changed",changed)
    assert written==changed==[2,39,77]
    for i,p in enumerate(paths):
        assert json.loads(p.read_text()) == pages[i]["reply" if i in changed else "old"]
    save("outcome",dict(written=written,changed=changed,preserved=len(paths)-len(written),
        scheduled_for=start,trigger=record["trigger"],status=record["status"]))

proc=subprocess.Popen([str(binary),"serve"],env=env,cwd=home,stdout=subprocess.DEVNULL,stderr=subprocess.STDOUT)
try:
    run()
finally:
    proc.terminate()
    try:
        proc.wait(10)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
