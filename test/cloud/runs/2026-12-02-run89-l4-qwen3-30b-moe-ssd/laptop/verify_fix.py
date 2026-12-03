import json, os, subprocess, sys, time, urllib.request
T = os.path.dirname(os.path.abspath(__file__))
exe = sys.argv[1]; HOME = os.path.join(T, "home"); ID = "minicpm-v-4.7-35b-a3b-gguf-Q6_K"
env = dict(os.environ, CLUAIZ_HOME=HOME, CLUAIZ_PORT="8011", CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1", CLUAIZ_MTP="off")
log = os.path.join(T, "out", "verify.server.log")
p = subprocess.Popen([exe, "-vv", "serve"], env=env, stdout=open(log, "w", encoding="utf-8"), stderr=subprocess.STDOUT)
for _ in range(300):
    try:
        if urllib.request.urlopen("http://127.0.0.1:8011/health", timeout=2).status == 200: break
    except Exception: time.sleep(1)
r = subprocess.run([sys.executable, os.path.join(T, "cep_load.py"), "8011", ID, os.path.join(HOME, "session.token")], capture_output=True, text=True)
print("load:", r.stdout[:120])
body = {"model": ID, "messages": [{"role": "user", "content": "Say hi."}], "max_tokens": 8, "temperature": 0, "think_mode": "off", "tool_search": False}
t0 = time.time()
out = json.loads(urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"}), timeout=900).read())
print("chat %.1f s:" % (time.time() - t0), out["choices"][0]["message"]["content"][:60])
p.terminate(); p.wait(60)
txt = open(log, encoding="utf-8", errors="replace").read()
print("Loading model lines:", txt.count("Loading model:"), "| Model unloaded lines:", txt.count("Model unloaded"))
