import json,urllib.request,urllib.error,time,sys,secrets
from pathlib import Path
key=secrets.token_hex(24)
token=Path("session.token").read_text().strip()
out=Path("../logs150/live")
out.mkdir(exist_ok=True)
assert token and __debug__
def post(path,payload,label):
    req=urllib.request.Request("http://localhost:8011/v1/"+path,json.dumps(payload).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
    start=time.monotonic()
    try:
        with urllib.request.urlopen(req,timeout=310) as r: reply=json.load(r)
    except urllib.error.HTTPError as e: reply={"http_error":e.code,"detail":e.read().decode()[:800]}
    text=json.dumps(reply,indent=2)
    assert key not in text and token not in text
    (out/(label+".json")).write_text(text)
    print(label,round(time.monotonic()-start,2),reply.get("error",{}).get("code"),flush=True)
    return reply
def cep(label,method,**args):
    return post("cep",dict(jsonrpc="2.0",id=1,method=method,params=args),label)
ref="connection:"+sys.argv[1]+":orders"
tool=dict(name="http-request",kind="plugin")
def save(label,value):
    return cep(label,"tools.set_settings",**tool,patch={"user_settings":{ref:value}})
def api(label,data,approval=None):
    meta={} if not approval else {"_meta":{"approval":approval}}
    return cep(label,"tools.call",**tool,fn="http_request",input=data,**meta)
setting=json.dumps(dict(origin="https://localhost:8011",methods=["DELETE"],kind="bearer",secret=key))
assert "result" in save("set",setting)
try:
    got=cep("get","tools.get_settings",**tool)
    assert any(x["name"]==ref and x["set"] for x in got["result"]["user_settings"])
    data=dict(connection=ref,url="https://localhost:8011/items?id=7",method="DELETE")
    assert api("wrong_method",dict(data,method="POST"))["error"]["code"]!=-32003
    assert api("wrong_origin",dict(data,url="https://example.com/"))["error"]["code"]!=-32003
    r=api("challenge",data)
    assert r["error"]["code"]==-32003
    aid=r["error"]["data"]["approval_id"]
    assert "result" in cep("approve","approvals.approve",approval_id=aid)
    assert api("tamper",dict(data,url=data["url"]+"1"),aid)["error"]["code"]==-32003
    r=api("approved",data,aid)
    assert r["result"]["code"]=="blocked"
    assert api("replay",data,aid)["error"]["code"]==-32003
finally:
    assert "result" in save("unset","")
assert "error" in api("removed",data)
for f in [Path("cep-audit.jsonl"),Path("config/tool_settings.json")]:
    if f.exists(): assert key not in f.read_text()
print("owner approval and denial checks passed",flush=True)
r=api("public",dict(url="https://example.com/",method="HEAD"))
assert r["result"]["http_status"]==200
r=cep("crawl","tools.call",kind="plugin",name="web-search",fn="web_crawl",input=dict(crawl_url="https://www.iana.org/",depth=1,max_pages=2))
assert "result" in r
models=cep("models","models.list")["result"]
model=next(x["id"] for x in models if "4b" in x["id"].lower())
import threading
def watch():
    while True:
        time.sleep(2)
        req=urllib.request.Request("http://localhost:8011/v1/cep",json.dumps(dict(jsonrpc="2.0",id=2,method="approvals.list",params={})).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
        with urllib.request.urlopen(req,timeout=10) as response:
            items=json.load(response)["result"]["pending"]
        for item in items:
            if item["principal"]!="agent" or item["method"]!="plugin:web-search":continue
            args=json.loads(item["target"])
            if args=={"crawl_url":"https://www.iana.org/","max_pages":2,"depth":1}:
                cep("approved-crawl","approvals.approve",approval_id=item["id"])
threading.Thread(target=watch,daemon=True).start()
r=post("chat/completions",dict(model=model,temperature=0,think_mode="off",max_steps=4,max_tokens=260,tool_search=True,messages=[dict(role="user",content="Use the installed web-search tool web_crawl with crawl_url https://www.iana.org/ and max_pages 2, depth 1. Report the two page titles and URLs from the tool. Do not guess.")]),"chat")
assert r.get("choices")
