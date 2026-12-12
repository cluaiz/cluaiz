import json, urllib.request, time
B='http://127.0.0.1:8011'
def post(path, body):
    r=urllib.request.Request(B+path,data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    try: return json.load(urllib.request.urlopen(r,timeout=900))
    except urllib.error.HTTPError as e: return {"http_error":e.code,"body":e.read().decode()[:500]}
sid=post('/v1/cep',{"jsonrpc":"2.0","id":1,"method":"sessions.create","params":{}})['result']['id']
filler=" ".join(f"Line {i}: the weather log says the river level was {i%97} cm and the wind was {i%13} km/h." for i in range(1400))
steps=[("gem/gemini-2.5-flash","Here is a long log, just reply OK.\n"+filler),
       ("gem/gemini-2.5-flash","Remember: the code word is MANGO. Reply OK."),
       ("qwen3-1.7b-iq4xs","What is the code word? One word."),
       ("granite31-3b-a800m-iq4xs","What is the code word? One word."),
       ("gem/gemini-2.5-flash","What is the code word, and what was the river level on line 5? Short.")]
for m,q in steps:
    t=time.time()
    d=post('/v1/chat/completions',{"model":m,"session_id":sid,"history":"engine","max_tokens":300,"temperature":0,"chat_template_kwargs":{"enable_thinking":False},"messages":[{"role":"user","content":q}]})
    if 'http_error' in d: print(m,'ERROR',d); continue
    u=d.get('usage',{}); a=(d['choices'][0]['message'].get('content') or '').strip()
    print(f"{m}: prompt={u.get('prompt_tokens')} {round(time.time()-t,1)}s | {a[:100]!r}")
print(sid)
