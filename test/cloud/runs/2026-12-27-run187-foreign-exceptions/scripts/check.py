# check.py <program folder> <label> <model> <kind:count,...> [slots]   Windows and Linux, server on 127.0.0.1:8011, home of its own.
# After a process end the server is started again and the next request goes on. The kinds open, dead2, normal, chat, budget are those of run 181's repro.py.
import json, os, subprocess, sys, threading, time, urllib.error, urllib.request
sys.stdout.reconfigure(encoding='utf-8')
WIN = os.name == 'nt'; ROOT = 'T:\\r186\\' if WIN else '/mnt/r186/'
B, LABEL, MODEL, KINDS = sys.argv[1:5]; SLOTS = int(sys.argv[5]) if len(sys.argv) > 5 else 0
SRC = r'C:\rt\home' if WIN else os.environ.get('SRC_HOME', os.path.expanduser('~/r181/home'))
H = os.path.join(ROOT, 'home'); OUT = os.path.join(ROOT, 'out'); LOG = os.path.join(OUT, LABEL + '.server.log')
os.makedirs(H + '/config', exist_ok=True)
reg = json.load(open(SRC + '/config/model_registry.json', encoding='utf-8'))['installed_models']
json.dump({'installed_models': {k: v for k, v in reg.items() if k.startswith('qwen3')}}, open(H + '/config/model_registry.json', 'w'))
if os.path.exists(H + '/config/settings.json'): os.remove(H + '/config/settings.json')
if SLOTS: json.dump({'serving': {'slots': SLOTS, 'ctx_per_slot': 2048}}, open(H + '/config/settings.json', 'w'))
THROW = os.path.join(ROOT, 'tmp', 'throw'); proc = None; ends = []; rows = []; out = open(os.path.join(OUT, LABEL + '.jsonl'), 'w', encoding='utf-8')
def alive():
    try: return urllib.request.urlopen('http://127.0.0.1:8011/health', timeout=5).status == 200
    except OSError: return False
def start():
    global proc
    if alive(): raise SystemExit('port 8011 is taken')
    e = dict(os.environ, CLUAIZ_HOME=H, CLUAIZ_HOST='127.0.0.1', CLUAIZ_PORT='8011', CLUAIZ_NONINTERACTIVE='1', NO_COLOR='1')
    if os.path.exists(ROOT + 'throw_decode.so') and 'throw' in KINDS: e.update(LD_PRELOAD=ROOT + 'throw_decode.so', THROW_FILE=THROW)
    log = open(LOG, 'ab'); proc = subprocess.Popen([os.path.join(B, 'cluaiz.exe' if WIN else 'cluaiz'), '-v', 'serve'], env=e, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    for _ in range(600):
        if alive(): return
        if proc.poll() is not None: raise SystemExit(f'server ended at its start: {proc.returncode}')
        time.sleep(.5)
    raise SystemExit('no answer in 300 s')
W = {'type': 'function', 'function': {'name': 'get_weather', 'description': 'Weather of a city', 'parameters': {'type': 'object', 'properties': {'city': {'type': 'string'}}, 'required': ['city']}}}
NOTE = {'type': 'function', 'function': {'name': 'save_note', 'description': 'Saves a note', 'parameters': {'type': 'object', 'properties': {'text': {'type': 'string'}}, 'required': ['text']}}}
TEXT = '<think> one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen'
ASK = 'What is the weather in Pune?'
def body(kind, s):
    b = {'model': MODEL, 'messages': [{'role': 'system', 'content': 'You are a helpful assistant.'}, {'role': 'user', 'content': ASK}], 'stream': False, 'max_tokens': 600, 'think_mode': 'on', 'seed': s, 'temperature': 0.8, 'tools': [W]}
    # Token ids of Qwen3.5: 248058 <tool_call>, 248069 </think>
    if kind in ('open', 'openstream'): b['logit_bias'] = {'248058': 10, '248069': -100}
    if kind == 'openstream': b['stream'] = True
    if kind == 'budget': b.update(logit_bias={'248069': -100}, reasoning_effort=8 + s % 60)
    if kind in ('dead2', 'chat', 'nothink', 'turns', 'throw'): b.pop('tools')
    if kind == 'dead2': b.update(grammar='root ::= "a" <[248319]>', think_mode='off')
    if kind in ('chat', 'nothink', 'throw'): b['messages'][1]['content'] = 'Say in one sentence why the sky is blue.'
    if kind in ('nothink', 'throw'): b['think_mode'] = 'off'
    if kind == 'turns': b.update(think_mode='off', messages=[{'role': 'user', 'content': 'My cat is called Biscuit.'}, {'role': 'assistant', 'content': 'A lovely name.'}, {'role': 'user', 'content': 'What is my cat called? One word.'}])
    if kind == 'result': b['messages'] += [{'role': 'assistant', 'content': '', 'tool_calls': [{'id': 'c1', 'type': 'function', 'function': {'name': 'get_weather', 'arguments': '{"city":"Pune"}'}}]}, {'role': 'tool', 'tool_call_id': 'c1', 'content': '31 degrees, sunny'}]
    # The request's closing text holds the model's end token, where the grammar wants a call before the end
    if kind == 'endtoken': b.update(reasoning_budget_message='<|im_end|>', reasoning_effort='low', logit_bias={'248069': -100, '198': 6}, tool_choice='required')
    # A thinking tag in an argument, after a small thinking budget
    if kind == 'argument': b.update(tools=[NOTE], reasoning_effort=10, temperature=0.0, messages=[{'role': 'user', 'content': 'Call save_note with exactly this text, all of it: ' + TEXT}])
    return b
def good(kind, status, raw):
    if kind == 'endtoken': return status == 500 and 'no token fits' in raw or status == 200  # the request may fail, the process has to live
    if kind == 'dead2': return status == 500 and 'no token fits' in raw
    if kind == 'openstream': return status == 200 and 'get_weather' in raw and '[DONE]' in raw
    if status != 200: return False
    m = json.loads(raw)['choices'][0]['message']; calls = [(c['function']['name'], json.loads(c['function']['arguments'])) for c in m.get('tool_calls') or []]; text = (m.get('content') or '').lower()
    if kind in ('open', 'normal', 'budget'): return len(calls) == 1 and calls[0][0] == 'get_weather' and 'pune' in calls[0][1]['city'].lower()
    if kind == 'argument': return len(calls) == 1 and calls[0][1]['text'].strip() == TEXT
    if kind == 'result': return '31' in text
    if kind == 'turns': return 'biscuit' in text
    return len(text) > 20
def ask(kind, s):
    tok = open(H + '/session.token').read().strip()
    r = urllib.request.Request('http://127.0.0.1:8011/v1/chat/completions', json.dumps(body(kind, s)).encode(), {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + tok})
    try: a = urllib.request.urlopen(r, timeout=900); return a.status, a.read().decode('utf-8', 'replace')
    except urllib.error.HTTPError as e: return e.code, e.read().decode('utf-8', 'replace')
    except OSError as e: return 0, repr(e)
def short(raw):
    try: c = json.loads(raw)['choices'][0]; return {'finish': c.get('finish_reason'), **c['message']}
    except (ValueError, KeyError): return raw[-900:]
def one(kind, s):
    t = time.time(); status, raw = ask(kind, s)
    row = {'kind': kind, 'seed': s, 'ok': good(kind, status, raw), 'status': status, 's': round(time.time() - t, 1), 'answer': short(raw)}
    rows.append(row); out.write(json.dumps(row, ensure_ascii=False) + '\n'); out.flush(); print(kind, s, 'ok' if row['ok'] else 'NOT OK', status, row['s'], '' if row['ok'] else json.dumps(row['answer'])[:900], flush=True)
def restart_if_dead(kind):
    time.sleep(1)
    if proc.poll() is not None or not alive():
        try: proc.wait(20)
        except subprocess.TimeoutExpired: proc.kill(); proc.wait()
        tail = open(LOG, encoding='utf-8', errors='replace').read().strip().split('\n')[-3:]
        ends.append(kind); print('PROCESS END', proc.returncode, [x[-200:] for x in tail], flush=True); start()
start()
plan = [(k.split(':')[0], int(k.split(':')[1])) for k in KINDS.split(',')]
if SLOTS:
    for r in range(plan[0][1]):  # rounds; the kinds of the plan side by side
        t = [threading.Thread(target=one, args=(k, 100 * r + i)) for i, (k, _) in enumerate(plan)]; [x.start() for x in t]; [x.join() for x in t]; restart_if_dead('slots')
else:
    for kind, n in plan:
        for s in range(1, n + 1):
            if kind == 'throw':  # a decode throws in the prompt (0) or after some tokens; the next request has to answer
                open(THROW, 'w').write(str([0, 5, 1, 12][s % 4])); st, raw = ask(kind, s); print('  while llama_decode throws:', st, raw[-220:], flush=True); restart_if_dead(kind)
            one(kind, s); restart_if_dead(kind)
proc.terminate(); proc.wait()
names = list(dict.fromkeys(k for k, _ in plan))
print('DONE', LABEL, 'process ends:', len(ends), {k: ends.count(k) for k in ends}, '| right:', {k: f"{sum(r['ok'] for r in rows if r['kind'] == k)}/{sum(r['kind'] == k for r in rows)}" for k in names})
