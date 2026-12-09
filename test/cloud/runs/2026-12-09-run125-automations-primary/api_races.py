"""Live automation mutation races, isolated home/port8011; never prints the token."""
import concurrent.futures, hashlib, json, os, pathlib, socket, subprocess, tempfile, threading, time, urllib.request

REPO = pathlib.Path(__file__).resolve().parents[4]
OUT = pathlib.Path(__file__).resolve().parent

def main(extra=None, races=True):
    probe = socket.socket()
    try: probe.bind(('127.0.0.1',8011))
    finally: probe.close()
    home=pathlib.Path(tempfile.mkdtemp(prefix='cluaiz-automation-api-'))
    env=dict(os.environ,CLUAIZ_HOME=str(home),CLUAIZ_PORT='8011')
    with (OUT/'api-server.txt').open('w',encoding='utf-8') as log:
        process=subprocess.Popen([str(REPO/'target/debug/cluaiz.exe'),'serve'],env=env,stdout=log,stderr=log,creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        try:
            for _ in range(120):
                if process.poll() is not None: raise RuntimeError('Isolated Engine exited during startup')
                try:
                    urllib.request.urlopen('http://127.0.0.1:8011/health',timeout=1).read()
                    if (home/'session.token').exists(): break
                except OSError: pass
                time.sleep(.25)
            else: raise RuntimeError('Isolated Engine startup timed out')
            token=(home/'session.token').read_text().strip()
            def call(method,**params):
                body=json.dumps(dict(jsonrpc='2.0',id=1,method=method,params=params)).encode()
                request=urllib.request.Request('http://127.0.0.1:8011/v1/cep',data=body,headers={'Content-Type':'application/json','Authorization':'Bearer '+token})
                with urllib.request.urlopen(request,timeout=60) as response:return json.load(response)
            def result(method,**params):
                reply=call(method,**params)
                assert 'error' not in reply,(method,reply)
                return reply['result']
            count=7 if races else 0
            for mode in (['files','db'] if races else []):
                project=result('projects.create',name='Automation '+mode)
                folder=project.get('work_dir') or project.get('folder')
                assert folder,project
                result('workspace.set',path=str(pathlib.Path(folder).expanduser()))
                if mode=='db':
                    result('storage.set_store',name='automation-db',kind='sql',url='sqlite:'+str(home/'automation.db').replace('\\','/'))
                    result('storage.set_rule',level='default',rule={'primary':'automation-db'})
                base={'automation':'cluaiz.automation/1','name':'race-'+mode,'on':[{'id':'first','manual':{}},{'id':'second','manual':{}}],'steps':[{'set':{'ok':True}}]}
                barrier=threading.Barrier(2)
                def save(index):
                    barrier.wait()
                    definition=dict(base,description='writer '+str(index))
                    return call('automations.save',automation=definition,enable=False,overwrite=False)
                with concurrent.futures.ThreadPoolExecutor(2) as pool: replies=list(pool.map(save,range(2)))
                assert sum('result' in reply for reply in replies)==1,replies
                error=next(reply['error'] for reply in replies if 'error' in reply)
                assert error.get('data',{}).get('type')=='automation_exists',error
                result('automations.enable',name=base['name'])
                barrier=threading.Barrier(2)
                def disable(name):
                    barrier.wait()
                    return result('automations.disable',name=base['name'],triggers=[name])
                with concurrent.futures.ThreadPoolExecutor(2) as pool:list(pool.map(disable,['first','second']))
                view=result('automations.get',name=base['name'])
                states={item['id']:item['status'] for item in view['automation']['triggers']}
                assert states['first']=='disabled' and states['second']=='disabled',view
                result('automations.delete',name=base['name'])
                assert result('automations.list')['automations']==[]
                if mode=='files':
                    clock={'automation':'cluaiz.automation/1','name':'clock-recovery','on':[{'id':'tick','every':'1m'}],'steps':[{'set':{'ok':True}}]}
                    result('automations.save',automation=clock,enable=False)
                    project_text=project['id'].lower()
                    key=hashlib.sha256(project_text.encode()).hexdigest()[:8]
                    state=home/'memory/sessions'/('auto_'+key+'_clock-recovery')/'state/triggers.json'
                    state.mkdir(parents=True)
                    failed=call('automations.enable',name=clock['name'])
                    assert 'error' in failed,failed
                    time.sleep(1)
                    state.rmdir()
                    started=time.monotonic()
                    while time.monotonic()-started<40:
                        reply=call('automations.get',name=clock['name'])
                        if state.is_file() and 'result' in reply and reply['result']['automation']['triggers'][0]['status']=='active':break
                        time.sleep(.5)
                    else:raise AssertionError('Clock did not recover after storage became readable')
                    kept=json.loads(state.read_text())
                    assert kept['tick']['since'] and kept['tick']['last_planned'],kept
                    result('automations.delete',name=clock['name'])
                    print(json.dumps(dict(clock_state_recovery='PASS',seconds=round(time.monotonic()-started,2))),flush=True)
                if mode=='db':result('storage.set_rule',level='default',rule={'primary':'files'})
                print(json.dumps(dict(mode=mode,duplicate_create='PASS',both_trigger_disables='PASS',delete='PASS')),flush=True)
            if extra: count += extra(call,result,home)
        finally:
            process.terminate()
            try:process.wait(timeout=20)
            except subprocess.TimeoutExpired:process.kill();process.wait(timeout=10)
    print(f'PASS: {count} live checks; only own Engine on8011 stopped; isolated home retained outside git',flush=True)

if __name__=='__main__':main()
