import json, urllib.request
B='http://127.0.0.1:8011'
def post(path, body):
    r=urllib.request.Request(B+path,data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    return json.load(urllib.request.urlopen(r,timeout=600))
sid=post('/v1/cep',{"jsonrpc":"2.0","id":1,"method":"sessions.create","params":{}})['result']['id']
big="The secret number is 4817. "+" ".join(f"Line {i}: the river level was {i%97} cm." for i in range(400))
msgs=[{"role":"user","content":big}]
for q in ("Number only: what is the secret number?","And the river level on line 5? Number only."):
    if len(msgs)>1: msgs.append({"role":"user","content":q})
    d=post('/v1/chat/completions',{"model":"gem/gemini-2.5-flash","session_id":sid,"max_tokens":50,"temperature":0,"messages":msgs})
    msgs.append({"role":"assistant","content":d['choices'][0]['message']['content']})
ev=post('/v1/cep',{"jsonrpc":"2.0","id":2,"method":"sessions.events","params":{"session_id":sid}})['result']['events']
print([ (e['kind'], e.get('role'), e.get('pos')) for e in ev if e['kind'].startswith('message')])
