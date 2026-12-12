import json, urllib.request, time, sys
B='http://127.0.0.1:8011'
def post(path, body, t=600):
    r=urllib.request.Request(B+path,data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    try: return json.load(urllib.request.urlopen(r,timeout=t))
    except urllib.error.HTTPError as e: return {"http_error":e.code,"body":e.read().decode()[:400]}
sid=post('/v1/cep',{"jsonrpc":"2.0","id":1,"method":"sessions.create","params":{}})['result']['id']
Q,G,R='qwen3-1.7b-iq4xs','gem/gemini-2.5-flash','granite31-3b-a800m-iq4xs'
facts=[('my city','Pune'),('my dog','Bruno'),('my car','red Swift'),('my job','teacher'),('my sport','kabaddi'),('my food','poha')]
order=[Q,G,R,Q,R,G,Q]
results=[]
for i,m in enumerate(order):
    if i<len(facts): q=f"Remember: {facts[i][0]} is {facts[i][1]}. Then answer: what is {facts[i-1][0] if i else facts[0][0]}? Reply in one short line."
    else: q="List every fact I told you (city, dog, car, job, sport, food). One short line."
    t=time.time()
    d=post('/v1/chat/completions',{"model":m,"session_id":sid,"history":"engine","max_tokens":300,"chat_template_kwargs":{"enable_thinking":False},"messages":[{"role":"user","content":q}]})
    if 'http_error' in d: print(i,m,'ERROR',d); results.append(False); continue
    a=d['choices'][0]['message'].get('content') or ''
    u=d.get('usage',{})
    exp = facts[i-1][1] if 0<i<len(facts) else (facts[0][1] if i==0 else None)
    ok = (exp.split()[-1].lower() in a.lower()) if exp else all(f[1].split()[-1].lower() in a.lower() for f in facts)
    results.append(ok)
    prev=order[i-1] if i else '-'
    print(f"{i} {prev} -> {m}: ok={ok} prompt={u.get('prompt_tokens')} load_ms={u.get('model_load_ms')} {round(time.time()-t,1)}s | {a.strip()[:110]!r}")
print("PASS" if all(results) else "FAIL", sum(results), "/", len(results), "session", sid)
