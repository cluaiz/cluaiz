import json, urllib.request
B='http://127.0.0.1:8011'
G='granite31-3b-a800m-iq4xs'
def chat(body):
    r=urllib.request.Request(B+'/v1/chat/completions',data=json.dumps(body).encode(),headers={'Content-Type':'application/json'})
    d=json.load(urllib.request.urlopen(r,timeout=600)); return (d['choices'][0]['message'].get('content') or '').strip()[:70]
# C: no switch; client history holds a tool call + result (OpenAI form)
msgs=[{"role":"user","content":"Remember: my city is Pune. Reply OK."},
 {"role":"assistant","content":"","tool_calls":[{"id":"c1","type":"function","function":{"name":"remember","arguments":"{\"kind\":\"fact\",\"text\":\"my city is Pune\"}"}}]},
 {"role":"tool","tool_call_id":"c1","content":"Noted as n:4 (proposed: the user confirms it in the App)."},
 {"role":"assistant","content":"OK."},
 {"role":"user","content":"What is my city? One short line."}]
for i in range(2): print("C granite, tool call in client history:", repr(chat({"model":G,"max_tokens":120,"temperature":0,"messages":msgs})))
msgs2=[m for m in msgs if m['role']!='tool' and not m.get('tool_calls')]
for i in range(2): print("D granite, same without the tool call:", repr(chat({"model":G,"max_tokens":120,"temperature":0,"messages":msgs2})))
