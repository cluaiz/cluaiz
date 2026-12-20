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
    folder = home / "workspace" / "pages"
    folder.mkdir(exist_ok=True)
    path = folder / "news.json"
    path.write_text('{"refresh":{},"content":"before"}')
    start = (dt.datetime.now(dt.timezone.utc)+dt.timedelta(seconds=10)).isoformat(timespec="seconds")
    flow={"automation":"cluaiz.automation/1","name":name,
          "on":[{"every":"1m","starting":start}],"concurrency":"skip",
          "permissions":{"methods":["fs.read","fs.write"],"folders":[str(folder)],
            "tools":["plugin:web-search/web_fetch"],"network":["site.test"],
            "scopes":["read","write","exec"],"outside_content":True},
          "steps":[
            {"id":"prior","call":"fs.read","with":{"path":str(path)}},
            {"set":{"old":{"expr":{"parse_json":{"var":"steps.prior.output.text"}}}}},
            {"id":"read","tool":"plugin:web-search/web_fetch",
             "with":{"url":"https://site.test/news","refresh":"${{ vars.old.refresh }}"}},
            {"id":"replace","call":"fs.write","when":{"all":[
                {"eq":[{"var":"steps.read.output.status"},"success"]},
                {"eq":[{"var":"steps.read.output.http_status"},200]},
                {"eq":[{"var":"steps.read.output.truncated"},False]},
                {"ne":[{"var":"steps.read.output.content"},{"var":"vars.old.content"}]}]},
              "with":{"path":str(path),"text":{"expr":{"to_json":{"var":"steps.read.output"}}}}}],
          "outputs":{"http":"${{ steps.read.output.http_status }}","state":"${{ steps.read.output.status }}"}}
    save("flow",flow)
    save("validation",cep("automations.validate",automation=flow))
    save("saved",cep("automations.save",automation=flow,permissions_confirmed=True,enable=True))
    snapshots=[snapshot([path])]
    for count in [1,2]:
        for _ in range(100):
            runs=cep("automations.runs",name=name)["runs"]
            if len(runs)>=count and runs[0]["status"] in ("succeeded","failed","cancelled","waiting"):
                break
            time.sleep(1)
        save("runs"+str(count),runs)
        assert len(runs)==count, len(runs)
        rec=runs[0]
        save("record"+str(count),cep("automations.run_get",run_id=rec["run_id"]))
        print(rec["status"],rec.get("outputs"),str(rec.get("error"))[:200],flush=True)
        assert rec["status"]=="succeeded" and rec["trigger"]["kind"]=="every"
        snapshots.append(snapshot([path]))
        save("snapshots",snapshots)
        assert rec["outputs"]["http"]==[200,304][count-1]
        saved=json.loads(path.read_text())
        save("file"+str(count),saved)
        assert saved["content"]=="updated" and saved["refresh"]["etag"]=='"new"'
    save("disabled",cep("automations.disable",name=name))
    assert snapshots[0]!=snapshots[1] and snapshots[1]==snapshots[2]
    print("200 wrote, 304 preserved")

import shutil
install=home/"tools/plugins/web-search"
install.mkdir(parents=True)
for f in ["package.json","cluaiz_plugin_web_search.wasm","README.md","SKILL.md"]:
    shutil.copyfile(base/"fixture148"/f,install/f)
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
