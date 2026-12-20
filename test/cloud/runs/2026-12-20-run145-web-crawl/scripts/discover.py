from pathlib import Path
import json,urllib.request,urllib.error,time
token=Path("home145/session.token").read_text().strip()
def post(path,body):
    req=urllib.request.Request("http://localhost:8011/v1/"+path,json.dumps(body).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
    try:
        with urllib.request.urlopen(req,timeout=220) as r: return json.load(r)
    except urllib.error.HTTPError as e: return {"http_error":e.code,"detail":e.read().decode()[:300]}
def cep(method,params):
    return post("cep",dict(jsonrpc="2.0",id=1,method=method,params=params))
def save(name,obj):
    Path("logs145/"+name+".json").write_text(json.dumps(obj,indent=2).replace(token,"<redacted>"))

url="https://www.iana.org/help/example-domains"
def call(name,args):
    r=cep("tools.call",dict(kind="plugin",name="web-search",fn=name,input=args))
    save(name,r)
    return r["result"]
r=call("web_discover",dict(discover_url=url))
print(r["status"],len(r.get("links",[])))
assert any(l["url"]=="https://www.iana.org/domains" for l in r["links"])
assert len({l["url"] for l in r["links"]})==len(r["links"])
print("discovery ok")
