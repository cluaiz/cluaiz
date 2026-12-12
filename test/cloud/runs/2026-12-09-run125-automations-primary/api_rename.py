"""Rename a registered project while a real automation waits; native and SQLite primaries."""
import json,pathlib,time
import api_races

def check_rename(call,result,home):
    failures=[]
    result('workspace.set',path=str(home/'workspace'))
    standalone={'automation':'cluaiz.automation/1','name':'default-check','steps':[{'set':{'ok':True}}],'outputs':{'ok':'${{ vars.ok }}'}}
    started=result('automations.run',automation=standalone,permissions_confirmed=True)
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
        view=result('automations.run_get',run_id=started['run_id'])['run']
        if view['status'] in ['succeeded','failed']:break
        time.sleep(.1)
    assert view['status']=='succeeded' and view['outputs']=={'ok':True},view
    print(json.dumps({'default_workspace_run':'PASS'}),flush=True)
    for mode in ['files','db']:
        if mode=='db':
            result('storage.set_store',name='rename-db',kind='sql',url='sqlite:'+str(home/'rename.db').replace('\\','/'))
            result('storage.set_rule',level='default',rule={'primary':'rename-db'})
        project=result('projects.create',name='Rename running '+mode)
        old=pathlib.Path(project.get('work_dir') or project['folder']).expanduser()
        result('workspace.set',path=str(old))
        definition={'automation':'cluaiz.automation/1','name':'rename-check','inputs':{'value':{'type':'integer'}},'on':[{'manual':{}},{'event':'rename-probe','inputs':{'value':7}},{'engine':'automation.finished','inputs':{'value':7},'filter':{'eq':[{'var':'trigger.data.automation'},'rename-check']}}],
            'steps':[{'set':{'was':{'expr':{'previous':'inputs.value'}},'changed':{'expr':{'changed':'inputs.value'}}}},{'id':'pause','wait':{'for':'8s'}},{'emit':'rename-probe','with':{'ok':True}}],
            'outputs':{'was':'${{ vars.was }}','changed':'${{ vars.changed }}'}}
        target={'automation':'cluaiz.automation/1','name':'rename-target','on':[{'event':'rename-probe'}],'steps':[{'set':{'ok':True}}],'outputs':{'ok':'${{ vars.ok }}'}}
        result('automations.save',automation=target,enable=True)
        result('automations.save',automation=definition,enable=True)
        launched=result('automations.run',name=definition['name'],inputs={'value':1})
        run_id=launched['run_id']
        deadline=time.monotonic()+10
        while time.monotonic()<deadline:
            view=result('automations.run_get',run_id=run_id)
            if view['run']['status']=='waiting':break
            time.sleep(.1)
        else:raise AssertionError('Automation never entered its wait before rename')
        renamed=result('projects.update',id=project['id'],revision=project['revision'],name='Renamed running '+mode)
        new=pathlib.Path(renamed.get('work_dir') or renamed['folder']).expanduser()
        assert old!=new and not old.exists() and new.is_dir(), 'Rename did not move the project once'
        result('workspace.set',path=str(new))
        def finish(which):
            deadline=time.monotonic()+20
            while time.monotonic()<deadline:
                record=result('automations.run_get',run_id=which)['run']
                if record['status'] in ['succeeded','failed','cancelled']:return record
                time.sleep(.1)
            raise AssertionError('Automation did not finish after rename')
        done=finish(run_id)
        checks={'running_run_succeeded':done['status']=='succeeded','old_folder_absent':not old.exists(),
            'definition_kept':result('automations.get',name=definition['name'])['automation']['enabled'] is True}
        again=call('automations.run',name=definition['name'],inputs={'value':2})
        if 'error' in again:
            checks['next_run_previous_kept']=False
            print(json.dumps({'mode':mode,'second_run_error':again['error']}),flush=True)
        else:
            second=finish(again['result']['run_id'])
            checks['next_run_previous_kept']=second['status']=='succeeded' and second['outputs']=={'was':1,'changed':True}
            print(json.dumps({'mode':mode,'second_status':second['status'],'second_outputs':second['outputs']}),flush=True)
        listed=result('automations.runs',name=definition['name'],project=str(new))['runs']
        checks['history_under_current_project']=any(row['run_id']==run_id for row in listed)
        time.sleep(1)
        checks['own_events_do_not_restart']=len(result('automations.runs',name=definition['name'])['runs'])==2
        target_runs=result('automations.runs',name='rename-target')['runs']
        checks['other_trigger_runs_after_rename']=len(target_runs)==2 and all(row['status']=='succeeded' for row in target_runs)
        checks['old_folder_absent_after_finish']=not old.exists()
        print(json.dumps({'mode':mode,'rename_checks':checks,'first_status':done['status'],'first_error':done.get('error')}),flush=True)
        failures.extend(mode+':'+key for key,value in checks.items() if not value)
        if mode=='db':result('storage.set_rule',level='default',rule={'primary':'files'})
    assert not failures,failures
    return 3

if __name__=='__main__':api_races.main(extra=check_rename,races=False)
