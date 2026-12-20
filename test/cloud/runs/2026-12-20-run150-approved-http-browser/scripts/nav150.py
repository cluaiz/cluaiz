import json, os, subprocess, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
if not __debug__: raise RuntimeError("Use enabled assertions")
root=Path.cwd()
log=root.parent/"logs150"
hits=[]
class Page(BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        hits.append(self.path)
        pages={"/":"""<title>Fixture</title><button id="next" onclick="location.href='/next'">Next</button><div style="height:1800px"></div><div id="product"></div>
        <script>setTimeout(()=>document.querySelector('#product').innerHTML='<p class="price">Price 42</p>',150)</script>""",
        "/next":"<title>Next</title><p id='refund'>Refund window 30 days</p>"}
        self.send_response(200 if self.path in pages else 404)
        self.send_header("Content-Type","text/html")
        self.end_headers()
        self.wfile.write(pages.get(self.path,"").encode())
server=ThreadingHTTPServer(("localhost",8011),Page)
threading.Thread(target=server.serve_forever,daemon=True).start()
env=dict(os.environ,CLUAIZ_HOME=str(root/"test-home"),CLUAIZ_PORT="8011",AGENT_BROWSER_SESSION="qa150",
    AGENT_BROWSER_EXECUTABLE_PATH=str(root/"chrome-headless-shell-linux64/chrome-headless-shell"),
    LD_LIBRARY_PATH=str(root/"libs/usr/lib/x86_64-linux-gnu"),AGENT_BROWSER_CONTENT_BOUNDARIES="1")
Path(env['CLUAIZ_HOME']).mkdir(exist_ok=True)
cmd=root/"package/bin/agent-browser-linux-x64"
calls=[]
proc=subprocess.Popen([cmd,"mcp","--tools","core,debug,network"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def rpc(method,params):
    print(json.dumps(dict(id=len(calls)+1,jsonrpc="2.0",method=method,params=params)),file=proc.stdin,flush=True)
    while True:
        reply=json.loads(proc.stdout.readline())
        if "id" in reply: return reply
rpc("initialize",{"protocolVersion":"2025-11-25","clientInfo":{"name":"qa","version":"1"},"capabilities":{}})
print(json.dumps(dict(jsonrpc="2.0",method="notifications/initialized")),file=proc.stdin,flush=True)
def call(tool,**args):
    reply=rpc("tools/call",dict(name="agent_browser_"+tool,arguments=args))
    calls.append(dict(name=tool,args=args,reply=reply))
    (log/"browser.json").write_text(json.dumps(calls,indent=2))
    print(tool,str(reply)[:185],flush=True)
    assert "error" not in reply and not reply["result"].get("isError")
    return json.dumps(reply)
try:
    call("open",url="http://localhost:8011/")
    assert "Fixture" in call("get_title")
    call("wait_for_selector",selector="#product .price",state="attached")
    assert "Price 42" in call("get_text",selector="#product .price")
    call("scroll",direction="down",amount=900)
    assert "Next" in call("snapshot",interactive=True)
    call("scroll",direction="up",amount=900)
    call("click",selector="#next")
    call("get_url")
    print(hits,flush=True)
    call("wait_for_selector",selector="#refund",state="attached")
    assert "/next" in call("get_url")
    assert "30 days" in call("get_text",selector="#refund")
    call("back")
    call("wait_for_selector",selector="#product .price",state="attached")
    call("forward")
    assert "Next" in call("get_title")
    call("reload")
    assert "30 days" in call("get_text",selector="#refund")
    call("screenshot",path=str(root/"fixture.png"),fullPage=True)
    assert (root/"fixture.png").read_bytes().startswith(b"\x89PNG")
    print("browser ok",hits)
finally:
    server.shutdown()
    call("close")

    proc.terminate()
