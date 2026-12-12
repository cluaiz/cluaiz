import json, urllib.request, sys
B='http://127.0.0.1:8011'
def post(path, body):
    r=urllib.request.Request(B+path,data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    return json.load(urllib.request.urlopen(r,timeout=600))
for size in (int(a) for a in sys.argv[1:]):
    sid=post('/v1/cep',{"jsonrpc":"2.0","id":1,"method":"sessions.create","params":{}})['result']['id']
    pad=" ".join(f"Line {i}: the river level was {i%97} cm." for i in range(size//32))
    q1=f"The secret number is 4817. Here is padding, ignore it: {pad}\nReply OK."
    a=[]
    for q in (q1,"What was the secret number in my first message? Number only."):
        d=post('/v1/chat/completions',{"model":"gem/gemini-2.5-flash","session_id":sid,"history":"engine","max_tokens":100,"temperature":0,"messages":[{"role":"user","content":q}]})
        a.append(((d['choices'][0]['message'].get('content') or '').strip()[:40], d['usage']['prompt_tokens']))
    print(f"first message {len(q1)} bytes:", a)
