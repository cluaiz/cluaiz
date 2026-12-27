# state_check.py <program folder> <label> <model> [mtp] [only=saved]: Linux. One call of llama.cpp throws while a request runs or the model is
# unloaded (throw_state.cpp). The process has to live, and the next request has to be answered right. After a process end
# the server is started again. Isolated home, port 8011.
import json, os, subprocess, sys, time, urllib.error, urllib.request
ROOT = os.environ['ROOT']; B, LABEL, MODEL = sys.argv[1:4]; MTP = 'mtp' in sys.argv[4:]
H = ROOT + '/home'; LOG = f'{ROOT}/out/{LABEL}.server.log'; THROW = ROOT + '/tmp/throw'; ROUNDS = 3; proc = None
def http(path, body=None, timeout=300):
    head = {'Content-Type': 'application/json'}
    if body is not None: head['Authorization'] = 'Bearer ' + open(H + '/session.token').read().strip()
    r = urllib.request.Request('http://127.0.0.1:8011' + path, body and json.dumps(body).encode(), head)
    try: a = urllib.request.urlopen(r, timeout=timeout); return a.status, a.read().decode()
    except urllib.error.HTTPError as e: return e.code, e.read().decode('utf-8', 'replace')
    except OSError as e: return 0, repr(e)
def alive(): return http('/health', timeout=5)[0] == 200
def start():
    global proc
    if alive(): raise SystemExit('port 8011 is taken')
    e = dict(os.environ, CLUAIZ_HOME=H, CLUAIZ_HOST='127.0.0.1', CLUAIZ_PORT='8011', CLUAIZ_NONINTERACTIVE='1', NO_COLOR='1', THROW_FILE=THROW, LD_PRELOAD=ROOT + '/throw_state.so', CLUAIZ_MTP='on' if MTP else 'off')
    log = open(LOG, 'ab'); proc = subprocess.Popen([B + '/cluaiz', '-v', 'serve'], env=e, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    for _ in range(600):
        if alive(): return
        if proc.poll() is not None: raise SystemExit(f'server ended at its start: {proc.returncode}')
        time.sleep(.5)
    raise SystemExit('no answer')
LONG = 'You are a helpful guide. ' + ' '.join(f'Rule {i}: be friendly and keep the answer short.' for i in range(1, 25))
CITY = [('France', 'paris'), ('Italy', 'rome'), ('Japan', 'tokyo')]
def ask(k, session=None):
    b = {'model': MODEL, 'stream': False, 'max_tokens': 60, 'think_mode': 'off', 'temperature': 0, 'messages': [{'role': 'system', 'content': LONG}, {'role': 'user', 'content': f'What is the capital of {CITY[k][0]}? Answer in one sentence.'}]}
    if session: b['session_id'] = session
    status, raw = http('/v1/chat/completions', b)
    text = json.loads(raw)['choices'][0]['message']['content'] if status == 200 else raw[-250:]
    return status, text, status == 200 and CITY[k][1] in text.lower()
def cep(method, params): return http('/v1/cep', {'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params})
def unload(): return cep('models.unload', {'all': True})
def session(): return json.loads(cep('sessions.create', {'title': 'test'})[1])['result']['id']
# (what throws, how the request is made): plain = a chat; again = a chat after another with the same beginning;
# saved = a session is asked, then another one, then the first again; unload = the model is unloaded
CASES = [('common_speculative_begin 0', 'plain'), ('common_speculative_process 0', 'plain'), ('common_speculative_process 5', 'plain'), ('common_speculative_draft 1', 'plain'), ('common_speculative_accept 0', 'plain'),
         ('mtp_seq_rm 0', 'plain'), ('mtp_seq_rm 6', 'plain'), ('wait 0', 'unload')] if MTP else [
    ('llama_state_seq_get_size_ext 0', 'again'), ('in:llama_state_seq_get_data_ext 0', 'again'), ('in:llama_state_seq_set_data_ext 0', 'again'),
    ('in:llama_state_seq_save_file 0', 'saved'), ('in:llama_state_seq_load_file 0', 'saved'), ('wait 0', 'unload')]
for f in (THROW, THROW + '.done'):
    if os.path.exists(f): os.remove(f)
start(); print('first', ask(0), flush=True); total = {}; only = [a[5:] for a in sys.argv if a.startswith('only=')]
for what, how in CASES:
    if only and how not in only: continue
    row = total.setdefault(f'{what} {how}', {'thrown': 0, 'process ended': 0, 'the request': [], 'next right': 0})
    for k in range(ROUNDS):
        if how == 'saved': a, b = session(), session()
        if how == 'again': ask((k + 1) % 3)
        if how == 'saved': ask(k, a); ask((k + 1) % 3, b)
        if how == 'unload': ask(k)
        time.sleep(1); open(THROW, 'w').write(what)
        got = unload() if how == 'unload' else ask(k, a if how == 'saved' else None); time.sleep(1.5)
        if os.path.exists(THROW): os.remove(THROW)
        thrown = os.path.exists(THROW + '.done'); times = 0
        if thrown: times = len(open(THROW + '.done').readlines()); os.remove(THROW + '.done')
        dead = proc.poll() is not None or not alive(); row['thrown'] += thrown; row['process ended'] += dead; row['the request'].append(got[0])
        print(what, how, f'thrown {times}x' if thrown else 'NOT THROWN', f'PROCESS END {proc.poll()}' if dead else 'alive', got, flush=True)
        if dead: proc.kill(); proc.wait(); start()
        nxt = ask(k); row['next right'] += nxt[2]; print('   next', 'ok' if nxt[2] else 'NOT OK', nxt[:2], flush=True)
proc.terminate(); proc.wait(); print('DONE', LABEL, MODEL)
for k, v in total.items(): print(f"{k:48} thrown {v['thrown']}/{ROUNDS}  process ended {v['process ended']}  the request {v['the request']}  next right {v['next right']}/{ROUNDS}")
