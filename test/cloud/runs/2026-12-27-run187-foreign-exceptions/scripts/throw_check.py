# throw_check.py <program folder> <label> <model> [mtp | slots | embed]: Linux and Windows. In each case one function of llama.cpp throws once
# while a request runs. The process has to live, and the same request sent again has to be answered. After a process end
# the server is started again. Isolated home, port 8011.
import base64, json, os, struct, subprocess, sys, time, urllib.error, urllib.request, zlib
sys.stdout.reconfigure(encoding='utf-8')
WIN = os.name == 'nt'; ROOT = 'T:\\r186\\' if WIN else '/mnt/r186/'; B, LABEL, MODEL = sys.argv[1:4]; MTP, SLOTS, EMBED = (k in sys.argv[4:] for k in ('mtp', 'slots', 'embed'))
SRC = r'C:\rt\home' if WIN else ROOT + 'speech-home' if EMBED else os.path.expanduser('~/r116/home' if MTP else '~/r112/golden_home')
H = ROOT + 'home-throw'; LOG = f'{ROOT}out/{LABEL}.server.log'; THROW = ROOT + 'tmp/throw'; ROUNDS = 3
os.makedirs(H + '/config', exist_ok=True)
reg = json.load(open(SRC + '/config/model_registry.json', encoding='utf-8'))['installed_models']
json.dump({'installed_models': {MODEL: reg[MODEL]}}, open(H + '/config/model_registry.json', 'w'))
if os.path.exists(H + '/config/settings.json'): os.remove(H + '/config/settings.json')
if SLOTS: json.dump({'serving': {'slots': 4, 'ctx_per_slot': 2048}}, open(H + '/config/settings.json', 'w'))
def png(rgb, n=224):
    c = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    return b'\x89PNG\r\n\x1a\n' + c(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 2, 0, 0, 0)) + c(b'IDAT', zlib.compress((b'\0' + bytes(rgb) * n) * n)) + c(b'IEND', b'')
def alive():
    try: return urllib.request.urlopen('http://127.0.0.1:8011/health', timeout=5).status == 200
    except OSError: return False
def start():
    global proc
    if alive(): raise SystemExit('port 8011 is taken')
    e = dict(os.environ, CLUAIZ_HOME=H, CLUAIZ_HOST='127.0.0.1', CLUAIZ_PORT='8011', CLUAIZ_NONINTERACTIVE='1', NO_COLOR='1', THROW_FILE=THROW)
    if not WIN: e['LD_PRELOAD'] = ROOT + 'throw.so'
    if MTP: e['CLUAIZ_MTP'] = 'on'
    log = open(LOG, 'ab'); proc = subprocess.Popen([os.path.join(B, 'cluaiz.exe' if WIN else 'cluaiz'), '-v', 'serve'], env=e, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    for _ in range(600):
        if alive(): return
        if proc.poll() is not None: raise SystemExit(f'server ended at its start: {proc.returncode}')
        time.sleep(.5)
    raise SystemExit('no answer')
W = {'type': 'function', 'function': {'name': 'get_weather', 'description': 'Weather of a city', 'parameters': {'type': 'object', 'properties': {'city': {'type': 'string'}}, 'required': ['city']}}}
def ask(kind, k):
    b = {'model': MODEL, 'stream': False, 'max_tokens': 200, 'think_mode': 'off', 'temperature': 0}
    if kind == 'image':
        rgb = [(220, 20, 20), (20, 20, 220), (20, 160, 20)][k]
        b['messages'] = [{'role': 'user', 'content': [{'type': 'text', 'text': 'Which colour is this picture? One word.'}, {'type': 'image_url', 'image_url': {'url': 'data:image/png;base64,' + base64.b64encode(png(rgb)).decode()}}]}]
    elif kind == 'tool': b.update(messages=[{'role': 'user', 'content': f'What is the weather in {["Pune", "Delhi", "Paris"][k]}?'}], tools=[W], tool_choice='required')
    else: b['messages'] = [{'role': 'user', 'content': f'What is the capital of {["France", "Italy", "Japan"][k]}? Answer in one sentence.'}]
    if kind == 'embed': b = {'model': MODEL, 'input': ['one two three', 'four five', 'six'][k]}
    r = urllib.request.Request('http://127.0.0.1:8011/v1/' + ('embeddings' if kind == 'embed' else 'chat/completions'), json.dumps(b).encode(), {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + open(H + '/session.token').read().strip()})
    try: a = urllib.request.urlopen(r, timeout=600); m = json.loads(a.read())
    except urllib.error.HTTPError as e: return e.code, e.read().decode('utf-8', 'replace')[-300:]
    except OSError as e: return 0, repr(e)
    if kind == 'embed': return a.status, f"vector of {len(m['data'][0]['embedding'])} numbers"
    m = m['choices'][0]['message']; return a.status, json.dumps(m.get('tool_calls') or m['content'], ensure_ascii=False)
RIGHT = {'image': ['red', 'blue', 'green'], 'tool': ['pune', 'delhi', 'paris'], 'chat': ['paris', 'rome', 'tokyo'], 'embed': ['vector'] * 3}
# (function, its calls before it throws, the request)
CASES = [('llama_synchronize', 0, 'chat'), ('llama_decode', 0, 'chat'), ('llama_get_logits_ith', 0, 'tool')] if MTP else [('llama_decode', 4, 'chat'), ('llama_get_logits_ith', 6, 'tool')] if SLOTS else [('llama_get_embeddings_seq', 0, 'embed'), ('llama_memory_clear', 0, 'embed')] if EMBED else [
    ('llama_decode', 0, 'chat'), ('llama_decode', 4, 'chat'), ('llama_get_logits_ith', 0, 'chat'), ('llama_get_logits_ith', 0, 'tool'), ('llama_get_logits_ith', 6, 'tool'),
    ('mtmd_helper_eval_chunk_single', 0, 'image'), ('mtmd_encode_chunk', 0, 'image'), ('mtmd_helper_decode_image_chunk', 0, 'image'), ('llama_process', 0, 'image'), ('llama_memory_clear', 0, 'image')]
if os.path.exists(THROW): os.remove(THROW)
total = {}; start()
for kind in dict.fromkeys(c[2] for c in CASES): print('first', kind, ask(kind, 0), flush=True)
for name, after, kind in CASES:
    row = total.setdefault(f'{name}+{after} {kind}', {'thrown': 0, 'process ended': 0, 'the request': [], 'next right': 0})
    for k in range(ROUNDS):
        open(THROW, 'w').write(f'{name} {after}'); got = ask(kind, k); time.sleep(1.5); thrown = not os.path.exists(THROW)
        if not thrown: os.remove(THROW)
        dead = proc.poll() is not None or not alive(); row['thrown'] += thrown; row['process ended'] += dead; row['the request'].append(got[0])
        print(name, after, kind, 'thrown' if thrown else 'NOT THROWN', 'PROCESS END ' + str(proc.poll()) if dead else 'alive', got, flush=True)
        if dead: proc.kill(); proc.wait(); start()
        n = ask(kind, k); ok = n[0] == 200 and RIGHT[kind][k] in n[1].lower(); row['next right'] += ok; print('   next', 'ok' if ok else 'NOT OK', n, flush=True)
proc.terminate(); proc.wait(); print('DONE', LABEL, MODEL)
for k, v in total.items(): print(f"{k:44} thrown {v['thrown']}/{ROUNDS}  process ended {v['process ended']}  the request {v['the request']}  next right {v['next right']}/{ROUNDS}")
