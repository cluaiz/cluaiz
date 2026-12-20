from pathlib import Path
import json,urllib.request,urllib.error,time
token=Path("home/session.token").read_text().strip()
def post(path,body):
    req=urllib.request.Request("http://localhost:8011/v1/"+path,json.dumps(body).encode(),{"Authorization":"Bearer "+token,"Content-Type":"application/json"})
    try:
        with urllib.request.urlopen(req,timeout=220) as r: return json.load(r)
    except urllib.error.HTTPError as e: return {"http_error":e.code,"detail":e.read().decode()[:300]}
def cep(method,params):
    return post("cep",dict(jsonrpc="2.0",id=1,method=method,params=params))
def save(name,obj):
    Path("out/iana_"+name+".json").write_text(json.dumps(obj,indent=2).replace(token,"<redacted>"))
url="https://www.iana.org/help/example-domains"
models=[x["id"] for x in cep("models.list",{})["result"]]
print(models,flush=True)
model=next(x for x in models if "4b" in x.lower())
start=time.monotonic()
r=post("chat/completions",dict(model=model,temperature=0,max_tokens=240,think_mode="off",max_steps=4,tool_search=True,messages=[dict(role="user",content="Use the installed web-search tool web_fetch to read this website https://www.iana.org/help/example-domains with CSS selector .navigation a and attribute href. Return the exact links you fetched. Do not guess.")]))
save("chat",r)
print("elapsed",time.monotonic()-start,flush=True)
