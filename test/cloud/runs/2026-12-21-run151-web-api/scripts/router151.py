import json,urllib.request,urllib.error,time,sys,secrets
from pathlib import Path
key=secrets.token_hex(24)
token=Path("session.token").read_text().strip()
out=Path("../logs151/live")
out.mkdir(exist_ok=True)
assert not any(out.iterdir()), "use a fresh output directory for each run"
assert token and __debug__
def post(path,payload,label):
    req=urllib.request.Request("http://localhost:8011/v1/"+path,json.dumps(payload).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
    start=time.monotonic()
    try:
        with urllib.request.urlopen(req,timeout=510) as r: reply=json.load(r)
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
    for label, denied in [("wrong_method",dict(data,method="POST")), ("wrong_origin",dict(data,url="https://example.com/"))]:
        error=api(label,denied)["error"]
        assert error["code"]==-32010
        assert error["message"]=="Connection does not allow this origin or method"
        assert error["data"]["type"]=="tool_operation_failed"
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
batch=api("pages",dict(url="https://api.github.com/repos/rust-lang/rust/tags",query=[["per_page","1"]],pagination=dict(parameter="page",first=1,pages=2)))
assert batch["result"]["status"]=="success"
assert len(batch["result"]["pages"])==2 and batch["result"]["next_page"]==3
assert batch["result"]["pages"][0]["response"]["json"]!=batch["result"]["pages"][1]["response"]["json"]
r=api("public",dict(url="https://example.com/",method="HEAD"))
assert r["result"]["http_status"]==200
r=cep("crawl","tools.call",kind="plugin",name="web-search",fn="web_crawl",input=dict(crawl_url="https://www.iana.org/",depth=1,max_pages=2))
assert "result" in r
models=cep("models","models.list")["result"]
model=next(x["id"] for x in models if "4b" in x["id"].lower())
import threading
approved_crawls=[]
def watch():
    while True:
        time.sleep(2)
        req=urllib.request.Request("http://localhost:8011/v1/cep",json.dumps(dict(jsonrpc="2.0",id=2,method="approvals.list",params={})).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
        with urllib.request.urlopen(req,timeout=10) as response:
            items=json.load(response)["result"]["pending"]
        for item in items:
            if item["principal"]!="agent" or item["method"]!="plugin:web-search":continue
            args=json.loads(item["target"])
            (out/"requested.json").write_text(json.dumps(args,indent=2))
            if set(args)<= {"crawl_url","max_pages","depth","max_chars"} and args.get("crawl_url") in ["https://www.iana.org/", "https://www.iana.org"] and args.get("max_pages")==2 and args.get("depth",1)==1 and isinstance(args.get("max_chars",1000),int) and 1<=args.get("max_chars",1000)<=3000:
                approved=cep("approved-crawl","approvals.approve",approval_id=item["id"])
                approval=approved["result"]["approval"]
                assert approval["id"]==item["id"] and approval["status"]=="approved"
                assert json.loads(approval["target"])==args
                approved_crawls.append(item["id"])
threading.Thread(target=watch,daemon=True).start()
r=post("chat/completions",dict(model=model,temperature=0,think_mode="off",max_steps=4,max_tokens=260,tool_search=True,messages=[dict(role="user",content="Use the installed web-search tool web_crawl. Call with exactly these JSON arguments {\"crawl_url\":\"https://www.iana.org/\",\"max_pages\":2,\"depth\":1}. Report the two page titles and URLs from the tool. Do not guess.")]),"chat")
assert not r.get("error") and not r.get("http_error"), "chat returned an error"
assert r.get("choices"), "chat returned no choices"
assert approved_crawls, "no matching approval succeeded in this run"
assert (out/"approved-crawl.json").exists()
assert "https://www.iana.org/" in r["choices"][0]["message"]["content"]

content=r["choices"][0]["message"]["content"]
assert "Internet Assigned Numbers Authority" in content and "About us" in content
assert "https://www.iana.org/about" in content
assert not any(term in content.lower() for term in ("timeout", "denied", "error")), "model reported failure"
