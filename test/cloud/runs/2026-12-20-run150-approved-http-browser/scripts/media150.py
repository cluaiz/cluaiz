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
        pages["/assets"]="""<style>@font-face{font-family:x;src:url(/font.woff)}p{font-family:x}</style>
        <link href="/theme.css" rel="stylesheet"><img src="/pic.png"><p id="tag">Before</p>
        <audio preload="auto" src="/a.mp3"></audio><video preload="auto" src="/v.mp4"></video>
        <iframe src="/frame"></iframe><script src="/render.js"></script>
        <img src="http://localhost:PORT/out.png">"""
        pages["/render.js"]="document.querySelector('#tag').textContent='After'"
        self.send_response(200)
        self.send_header("Content-Type", {"/render.js":"application/javascript","/theme.css":"text/css","/a.mp3":"audio/mpeg","/v.mp4":"video/mp4"}.get(self.path,"text/html"))
        self.end_headers()
        self.wfile.write(pages.get(self.path,"").replace("PORT",str(outside.server_port)).encode())
outside=ThreadingHTTPServer(("localhost",0),Page)
threading.Thread(target=outside.serve_forever,daemon=True).start()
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
    results=[]
    for block in [False,True]:
        hits.clear()
        if block:
            call("network_route",url="**/*",resourceType="image,font,stylesheet,media,script",abort=True)
        call("open",url="http://localhost:8011/assets")
        time.sleep(1)
        text=call("get_text",selector="#tag")
        row={"blocked":block,"hits":hits.copy(),"rendered":"After" in text}
        results.append(row)
        print(row,flush=True)
        (log/"media.json").write_text(json.dumps(results,indent=2))
    call("network_unroute",url="**/*")
    assert results[0]["rendered"] and not results[1]["rendered"]
    assert "/pic.png" in results[0]["hits"] and "/pic.png" not in results[1]["hits"]
    print("media ok")
finally:
    server.shutdown()
    outside.shutdown()
    call("close")
    proc.terminate()
