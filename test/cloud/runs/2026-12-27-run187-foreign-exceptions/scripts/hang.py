# hang.py <program folder> <label> <chat model> <rounds>: the chat model stays loaded (in a process of its own: serving.isolate_models).
# In each round speech recognition, speech and an embedding owner have to load while chats come in, as at the start of a voice call.
# A request without an answer in 60 s is a hang; then a plain chat, a speech and a recognition request are tried. Isolated home, port 8011.
import base64, json, os, subprocess, sys, threading, time, urllib.error, urllib.request
sys.stdout.reconfigure(encoding='utf-8')
WIN = os.name == 'nt'; ROOT = 'T:\\r186\\' if WIN else '/mnt/r186/'; B, LABEL, CHAT, ROUNDS = sys.argv[1:4] + [int(sys.argv[4])]
SRC = r'C:\rt\home' if WIN else ROOT + 'speech-home'; H = ROOT + 'home-hang'; STT, TTS = 'whisper-base-INT8', 'kokoro-82m-v1.0-onnx-UINT8'
os.makedirs(H + '/config', exist_ok=True); reg = {}
for s in [SRC] + ([] if WIN else [os.path.expanduser('~/r112/golden_home')]): reg.update(json.load(open(s + '/config/model_registry.json', encoding='utf-8'))['installed_models'])
json.dump({'installed_models': {k: reg[k] for k in (STT, TTS, CHAT)}}, open(H + '/config/model_registry.json', 'w'))
json.dump({'serving': {'isolate_models': True}}, open(H + '/config/settings.json', 'w'))
U = 'http://127.0.0.1:8011'
def up():
    try: return urllib.request.urlopen(U + '/health', timeout=5).status == 200
    except OSError: return False
if up(): raise SystemExit('port 8011 is taken')
log = open(f'{ROOT}out/{LABEL}.server.log', 'wb')
proc = subprocess.Popen([os.path.join(B, 'cluaiz.exe' if WIN else 'cluaiz'), '-v', 'serve'], env=dict(os.environ, CLUAIZ_HOME=H, CLUAIZ_HOST='127.0.0.1', CLUAIZ_PORT='8011', CLUAIZ_NONINTERACTIVE='1', NO_COLOR='1'), cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
while not up(): time.sleep(.5)
def post(path, body, to=60):
    r = urllib.request.Request(U + path, json.dumps(body).encode(), {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + open(H + '/session.token').read().strip()})
    try:
        with urllib.request.urlopen(r, timeout=to) as f: return f.status, f.read()
    except urllib.error.HTTPError as e: return e.code, e.read()
    except OSError as e: return 0, repr(e).encode()
def chat(to=60): return post('/v1/chat/completions', {'model': CHAT, 'messages': [{'role': 'user', 'content': 'Say yes.'}], 'stream': False, 'max_tokens': 2, 'think_mode': 'off'}, to)
def speak(to=60): return post('/v1/audio/speech', {'model': TTS, 'input': 'What is the capital of France?', 'voice': 'af_heart'}, to)
def hear(sound, to=60): return post('/v1/audio/transcriptions', {'model': STT, 'language': 'en', 'file': 'data:audio/wav;base64,' + base64.b64encode(sound).decode()}, to)
def unload(m): return json.loads(post('/v1/cep', {'jsonrpc': '2.0', 'id': 1, 'method': 'models.unload', 'params': {'model': m}})[1])
hung = done = 0
try:
    print('chat', chat(300)[0], flush=True); s, said = speak(300); print('speech', s, len(said), 'bytes'); sound = open(ROOT + 'question.wav', 'rb').read()  # a spoken question
    h = hear(sound, 300); print('heard', h[0], h[1][:120], flush=True)
    for r in range(ROUNDS):
        for m in (STT, TTS): unload(m)
        res = []
        def job(kind, f):
            t = time.time(); s = f(); res.append((kind, s[0], round(time.time() - t, 1), '' if s[0] == 200 else s[1][:120].decode('utf-8', 'replace')))
        go = [threading.Thread(target=job, args=('hear', lambda: hear(sound))), threading.Thread(target=job, args=('speak', speak))]; [t.start() for t in go]
        def talk():
            while any(t.is_alive() for t in go) and not any(x[1] == 0 for x in res): job('chat', chat)
        more = [threading.Thread(target=talk) for _ in range(3)]; [t.start() for t in more]; [t.join() for t in go + more]
        done += 1; dead = [x for x in res if x[1] == 0]; bad = [x for x in res if x[1] not in (0, 200)]
        print('round', r + 1, 'HANG' if dead else 'ok', [x[:3] for x in res if x[0] != 'chat'], 'chats', sum(x[0] == 'chat' and x[1] == 200 for x in res), 'no answer:', len(dead), 'errors:', bad[:3], flush=True)
        if dead:
            hung += 1; print('   after it: process', 'alive' if proc.poll() is None and up() else 'ended', '| chat', chat(30)[0], '| speech', speak(30)[0], '| recognition', hear(sound, 30)[0], '(0 = no answer in 30 s)', flush=True); break
finally: proc.kill(); proc.wait()
print(f'DONE {LABEL}: rounds {done}, hangs {hung}')
