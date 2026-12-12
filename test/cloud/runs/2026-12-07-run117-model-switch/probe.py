"""Live single-session model switch probe. No Engine source changes or personal home access."""
import hashlib,json,os,socket,subprocess,tempfile,time,urllib.request,urllib.error
from pathlib import Path

RUN=Path(__file__).resolve().parent
REPO=RUN.parents[3]
WORK=REPO.parents[1]
EXE=REPO/'target/release/cluaiz.exe'
RAW=RUN/'raw.jsonl'
def record(kind,**data):
    text=json.dumps(dict(kind=kind,**data),ensure_ascii=False)
    text=text.replace(str(WORK),'<workspace>').replace(str(Path.home()),'<user>')
    key=os.environ.get('GEMINI_API_KEY','')
    if key:text=text.replace(key,'<key>')
    with RAW.open('a',encoding='utf-8') as f:f.write(text+'\n')
    print(kind,data.get('label',''),data.get('status',''),flush=True)

def main():
    # A stable hash and an open-for-write denial check guard against a concurrent build.
    previous=None
    for _ in range(60):
        current=(EXE.stat().st_size,EXE.stat().st_mtime_ns,hashlib.sha256(EXE.read_bytes()).hexdigest())
        if current==previous:break
        previous=current;time.sleep(5)
    else:raise RuntimeError('binary never stabilized')
    with socket.socket() as probe:probe.bind(('127.0.0.1',8011))
    record('setup',binary_sha256=current[2],binary_size=current[0],port=8011)
    sources=[WORK/'output/release-soak-home/config/model_registry.json',WORK/'Cluaiz-Technologies/cluaiz-app/node_modules/.cache/app-release-check-1206/engine-ybcu6hq9/config/model_registry.json']
    models={}
    for source in sources:
        for name,entry in json.loads(source.read_text())['installed_models'].items():
            if entry.get('category')=='chat' and entry.get('format_type')=='gguf' and any(f.get('is_primary') and (Path(entry['local_dir'])/f['name']).is_file() for f in entry['files']):models[name]=entry
    if len(models)<2:raise RuntimeError('two real local models required')
    names=list(models)[:2]
    with tempfile.TemporaryDirectory(prefix='cluaiz-run117-') as test_home:
        config=Path(test_home)/'config';config.mkdir()
        (config/'model_registry.json').write_text(json.dumps({'installed_models':{n:models[n] for n in names}}))
        env=dict(os.environ,CLUAIZ_HOME=test_home,CLUAIZ_PORT='8011',CLUAIZ_HOST='127.0.0.1')
        subprocess.run([str(EXE),'provider','add','gemini','--url','https://generativelanguage.googleapis.com/v1beta/openai','--key-env','GEMINI_API_KEY','--model','gemini-2.5-flash=1048576'],env=env,capture_output=True,check=True)
        server=subprocess.Popen([str(EXE),'serve'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            base='http://127.0.0.1:8011'
            for _ in range(90):
                try:urllib.request.urlopen(base+'/health',timeout=2).close();break
                except OSError:time.sleep(1)
            token=(Path(test_home)/'session.token').read_text().strip()
            def post(path,body):
                start=time.monotonic()
                req=urllib.request.Request(base+path,json.dumps(body).encode(),{'Content-Type':'application/json','Authorization':'Bearer '+token})
                try:
                    with urllib.request.urlopen(req,timeout=240) as r:status=r.status;reply=json.load(r)
                except urllib.error.HTTPError as e:status=e.code;reply=json.load(e)
                record('http',path=path,request=body,status=status,seconds=round(time.monotonic()-start,3),reply=reply)
                return reply
            def cep(method,**params):return post('/v1/cep',dict(jsonrpc='2.0',id=1,method=method,params=params))
            cep('config.set',section='optimization',patch={'custom_context_window':2048,'context_shifting':'auto','n_gpu_layers':0})
            created=cep('sessions.create',title='run117 model switching')
            session=created['result']['id']
            first='My first message is: violet otters carry seven lanterns.'
            def chat(model,text,**flags):
                return post('/v1/chat/completions',dict(model=model,session_id=session,history='engine',messages=[dict(role='user',content=text)],stream=False,temperature=0,max_tokens=64,think_mode='off',**flags))
            # One session throughout, including provider failures and recovery.
            sequence=[names[0],names[1],'gemini/gemini-2.5-flash',names[0],'gemini/gemini-2.5-flash',names[1],names[0]]
            for index,model in enumerate(sequence):
                record('switch',label=str(index),model=model)
                answer=chat(model,first if index==0 else 'What did I say first? Quote my first message.')
                content=answer.get('choices',[{}])[0].get('message',{}).get('content','') if answer.get('choices') else ''
                record('recall',model=model,status='PASS' if index==0 and bool(content) or 'violet' in content.lower() and 'lantern' in content.lower() else 'FAIL',answer=content)
                cep('sessions.messages',session_id=session)
                if index == 1:
                    for fill in range(4):chat(model,('Filler turn '+str(fill)+': ')+('amber river detail. '*120))
                # Inspect actual request report and preview a long conversation after each switch.
                reports=cep('context.reports',chat_id=session)
                record('reports_snapshot',model=model,data=reports)
                for rid in reports.get('result',{}).get('reports',[])[-1:]:cep('context.report',chat_id=session,request_id=rid)
                cep('context.preview',chat_id=session,request={'model':model,'history':'engine','messages':[{'role':'user','content':'long chat filler number detail. '*1600}],'max_tokens':32,'think_mode':'off'})
                tools=[{'type':'function','function':{'name':'marker','description':'Return the supplied marker','parameters':{'type':'object','properties':{'value':{'type':'string'}},'required':['value']}}}]
                for mode in ['off','on']:
                    body=dict(model=model,session_id=session,history='engine',messages=[{'role':'user','content':'Call marker with value violet.'}],stream=False,temperature=0.2,max_tokens=32,think_mode=mode,tools=tools,tool_choice={'type':'function','function':{'name':'marker'}})
                    post('/v1/chat/completions',body)
                cep('sessions.messages',session_id=session)
            record('final_messages',data=cep('sessions.messages',session_id=session))
        finally:server.kill();server.wait(timeout=10);record('cleanup',status='owned server stopped')
    assert hashlib.sha256(EXE.read_bytes()).hexdigest()==current[2],'binary changed during run'

if __name__=='__main__':main()
