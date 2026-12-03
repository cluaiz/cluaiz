import sys, json, os, time, urllib.request
sys.path.insert(0, '.')
from cep import *
chat = 'chat_20261203_run92_delete'
body = {'model': 'qwen3-4b-gguf-Q4_K_M', 'session_id': chat, 'max_tokens': 40, 'temperature': 0,
        'messages': [{'role': 'user', 'content': 'Say hello in five words. /no_think'}]}
req = urllib.request.Request('http://127.0.0.1:8000/v1/chat/completions', json.dumps(body).encode(),
                             {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + token()})
print('answer:', json.loads(urllib.request.urlopen(req, timeout=900).read())['choices'][0]['message']['content'].strip()[:80])
d = os.path.join(os.environ['CLUAIZ_HOME'], 'memory', 'chats', chat)
print('before delete:', sorted(os.listdir(d)))
print('delete:', json.dumps(cep('memory.delete', {'chat_id': chat})))
for i in range(12):
    time.sleep(10)
    if os.path.exists(d):
        print('FOLDER CAME BACK after', (i + 1) * 10, 's:', os.listdir(d)); break
else:
    print('folder still gone after 120 s')
