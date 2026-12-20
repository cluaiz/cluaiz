from pathlib import Path
import json,subprocess,zipfile
p=Path("package/bin/agent-browser-linux-x64").resolve()
proc=subprocess.Popen([p,"mcp","--tools","core,debug,network"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
for i,(method,params) in enumerate([("initialize",{"protocolVersion":"2025-11-25","clientInfo":{"name":"qa","version":"1"},"capabilities":{}}),("tools/list",{})]):
 print(json.dumps(dict(id=i,method=method,params=params,jsonrpc="2.0")),file=proc.stdin,flush=True)
 result=json.loads(proc.stdout.readline())
proc.terminate()
tools=result["result"]["tools"]
Path("../logs150/browser-tools.json").write_text(json.dumps(tools,indent=2))
print([t["name"].replace("agent_browser_","") for t in tools])
url=next(i["url"] for i in json.load(open("chrome.json"))["channels"]["Stable"]["downloads"]["chrome-headless-shell"] if i["platform"]=="linux64")
assert url.startswith("https://storage.googleapis.com/chrome-for-testing-public/")
subprocess.run(["curl","-fsSL",url,"-o","chrome.zip"],check=True)
zipfile.ZipFile("chrome.zip").extractall()
Path("chrome-headless-shell-linux64/chrome-headless-shell").chmod(0o755)
