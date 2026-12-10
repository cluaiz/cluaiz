import json, urllib.request, sys
B='http://127.0.0.1:8011'
def post(path, body):
    r=urllib.request.Request(B+path,data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    return json.load(urllib.request.urlopen(r,timeout=600))
first=sys.argv[1]; temp=float(sys.argv[2])
for n in range(3):
    sid=post('/v1/cep',{"jsonrpc":"2.0","id":1,"method":"sessions.create","params":{}})['result']['id']
    out=[]
    for m,q in [(first,"Remember: my city is Pune. Reply OK."),('granite31-3b-a800m-iq4xs',"What is my city? One short line.")]:
        d=post('/v1/chat/completions',{"model":m,"session_id":sid,"history":"engine","max_tokens":200,"temperature":temp,"messages":[{"role":"user","content":q}]})
        out.append((d['choices'][0]['message'].get('content') or '').strip()[:60])
    print(first.split('/')[-1][:12], 'temp',temp, out)
