import sys, json, os, time, urllib.request
sys.path.insert(0, '.')
from cep import *
chat = 'chat_20261203_realtest_' + str(int(time.time()))[-5:]
def ask(text, history):
    body = {'model': 'qwen3-4b-gguf-Q4_K_M', 'session_id': chat, 'max_tokens': 120, 'temperature': 0,
            'messages': history + [{'role': 'user', 'content': text + ' /no_think'}]}
    req = urllib.request.Request('http://127.0.0.1:8000/v1/chat/completions', json.dumps(body).encode(),
                                 {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + token()})
    t0 = time.time()
    r = json.loads(urllib.request.urlopen(req, timeout=900).read())
    return r['choices'][0]['message']['content'], time.time() - t0, r.get('usage', {})
a1, s1, u1 = ask('My favourite fruit is mango. Reply with one short sentence.', [])
print('turn 1', round(s1, 1), 's', u1, a1.strip()[:100])
hist = [{'role': 'user', 'content': 'My favourite fruit is mango. Reply with one short sentence. /no_think'}, {'role': 'assistant', 'content': a1}]
a2, s2, u2 = ask('What is my favourite fruit?', hist)
print('turn 2', round(s2, 1), 's', u2, a2.strip()[:100])
cep('memory.put_messages', {'chat_id': chat, 'messages': [
    {'id': 'u1', 'sender': 'user', 'text': 'My favourite fruit is mango.'}, {'id': 'a1', 'sender': 'assistant', 'text': a1},
    {'id': 'u2', 'sender': 'user', 'text': 'What is my favourite fruit?'}, {'id': 'a2', 'sender': 'assistant', 'text': a2}], 'write_id': 'real1'})
cep('memory.set_header', {'chat_id': chat, 'title': 'Real test: favourite fruit'})
d = os.path.join(os.environ['CLUAIZ_HOME'], 'memory', 'chats', chat)
for root, _, files in os.walk(d):
    for f in files:
        print('  ', os.path.relpath(os.path.join(root, f), d), os.path.getsize(os.path.join(root, f)))
print('mango' in a2.lower(), chat)
