# media_check.py <program folder> <label>: Linux. Each function throws once per round while an image is read; the process has to
# live, the next image has to be answered, and a chat without an image too.
import base64, json, os, struct, subprocess, sys, time, urllib.error, urllib.request, zlib
B, LABEL = sys.argv[1:3]; ROOT = '/mnt/r184/'; H = ROOT + 'home'; MODEL = 'qwen3.5-0.8b-gguf-Q4_K_M'; ROUNDS = 3
SRC = os.path.expanduser('~/r112/golden_home'); LOG = f'{ROOT}out/{LABEL}.server.log'; THROW = ROOT + 'tmp/throw'
os.makedirs(H + '/config', exist_ok=True)
reg = json.load(open(SRC + '/config/model_registry.json'))['installed_models']
json.dump({'installed_models': {k: v for k, v in reg.items() if k == MODEL}}, open(H + '/config/model_registry.json', 'w'))
def png(rgb, n=224):
    c = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    return b'\x89PNG\r\n\x1a\n' + c(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 2, 0, 0, 0)) + c(b'IDAT', zlib.compress((b'\0' + bytes(rgb) * n) * n)) + c(b'IEND', b'')
def alive():
    try: return urllib.request.urlopen('http://127.0.0.1:8011/health', timeout=5).status == 200
    except OSError: return False
def start():
    global proc
    if alive(): raise SystemExit('port 8011 is taken')
    e = dict(os.environ, CLUAIZ_HOME=H, CLUAIZ_HOST='127.0.0.1', CLUAIZ_PORT='8011', CLUAIZ_NONINTERACTIVE='1', NO_COLOR='1', LD_PRELOAD=ROOT + 'throw_media.so', THROW_FILE=THROW)
    log = open(LOG, 'ab'); proc = subprocess.Popen([B + '/cluaiz', '-v', 'serve'], env=e, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    for _ in range(240):
        if alive(): return
        time.sleep(.5)
    raise SystemExit('no answer')
def ask(rgb=None):
    text = 'Which colour is this picture? One word.' if rgb else 'What is the capital of France? One word.'
    content = [{'type': 'text', 'text': text}] + ([{'type': 'image_url', 'image_url': {'url': 'data:image/png;base64,' + base64.b64encode(png(rgb)).decode()}}] if rgb else [])
    b = {'model': MODEL, 'messages': [{'role': 'user', 'content': content}], 'stream': False, 'max_tokens': 40, 'think_mode': 'off', 'temperature': 0}
    r = urllib.request.Request('http://127.0.0.1:8011/v1/chat/completions', json.dumps(b).encode(), {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + open(H + '/session.token').read().strip()})
    try: a = urllib.request.urlopen(r, timeout=600); return a.status, json.loads(a.read())['choices'][0]['message']['content']
    except urllib.error.HTTPError as e: return e.code, e.read().decode()[-300:]
    except OSError as e: return 0, repr(e)
ends = 0; answered = [0, 0]; total = 0; start(); print('first image', ask((220, 20, 20)), flush=True)
for name in ('mtmd_helper_eval_chunk_single', 'mtmd_encode_chunk', 'mtmd_helper_decode_image_chunk', 'llama_process_in_media'):
    for k in range(ROUNDS):
        rgb, word = [((220, 20, 20), 'red'), ((20, 20, 220), 'blue'), ((20, 160, 20), 'green')][k]
        open(THROW, 'w').write(name); got = ask(rgb); time.sleep(1)
        thrown = not os.path.exists(THROW); dead = proc.poll() is not None
        print(name, 'thrown' if thrown else 'NOT THROWN', 'PROCESS END ' + str(proc.returncode) if dead else 'alive', got, flush=True)
        if not thrown: os.remove(THROW)
        if dead: ends += 1; start()
        total += 1; a = ask(rgb); b = ask(); answered[0] += a[0] == 200 and word in a[1].lower(); answered[1] += b[0] == 200 and 'paris' in b[1].lower()
        print('   next image', a, '| chat', b, flush=True)
proc.terminate(); proc.wait()
print(f'DONE {LABEL}: process ends {ends} of {total}; next image right {answered[0]}/{total}; next chat right {answered[1]}/{total}')
