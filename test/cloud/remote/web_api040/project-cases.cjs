// Installed-host cases. Uses only projects created in the isolated test home.
const assert = require('node:assert/strict');
module.exports = async ({cep,project}) => {
  const target = (await cep('projects.create',{name:'project-edge-fixture'})).result;
  assert(target?.id);
  const save = async (id,automation) => assert((await cep('automations.save',{
    project:id,automation,permissions_confirmed:true,overwrite:true,enable:true})).result);
  const get = async id => (await cep('automations.run_get',{run_id:id})).result?.run;
  const start = async () => {
    const result = (await cep('automations.run',{project,name:'edge-parent'})).result;
    assert(result?.run_id); return result.run_id;
  };
  const finish = async id => {
    for (let n=0;n<160;n++) {
      const run = await get(id); assert(run);
      if (['succeeded','failed','cancelled'].includes(run.status)) return run;
      await new Promise(resolve=>setTimeout(resolve,100));
    }
    throw new Error('project edge run deadline');
  };
  const parent = {automation:'cluaiz.automation/1',name:'edge-parent',permissions:{projects:[target.id]},
    steps:[{id:'child',run:'edge-child',project:target.id},{return:'${{ steps.child.output }}'}]};
  const child = {automation:'cluaiz.automation/1',name:'edge-child',permissions:{run_from:[project]},steps:[{return:'destination'}]};
  await save(project,parent); await save(target.id,child);
  const first = await start(); assert.equal((await finish(first)).outputs,'destination');
  const children = (await cep('automations.runs',{project:target.id,name:child.name})).result?.runs;
  assert(children?.some(run=>run.parent?.run_id===first && run.parent.project===project),'child history must identify its source run');
  const updated = await cep('projects.update',{id:target.id,revision:target.revision,name:'renamed-edge-fixture'});
  assert.equal(updated.result?.id,target.id);
  assert.equal((await finish(await start())).outputs,'destination','rename keeps stable project destination');
  // The child waits with old grants. Revoke only after the actual waiting run is visible.
  child.steps=[{wait:{for:'5s'}},{return:'must-not-return'}];
  await save(target.id,child);
  const waitingParent = await start();
  let waiting;
  for (let n=0;n<80;n++) {
    const runs = (await cep('automations.runs',{project:target.id,name:child.name})).result?.runs;
    waiting = runs?.find(run=>run.parent?.run_id===waitingParent && run.status==='waiting');
    if (waiting) break;
    await new Promise(resolve=>setTimeout(resolve,50));
  }
  assert(waiting,'child never reached the waiting state');
  await save(project,{...parent,permissions:{},steps:[{return:'source grant revoked'}]});
  const revoked = await finish(waitingParent);
  assert.equal(revoked.status,'failed'); assert.equal(revoked.error?.kind,'permission');
  assert.notEqual(revoked.outputs,'must-not-return');
  // A -> B -> A has bilateral grants but must still stop on ancestry.
  await save(project,{...parent,permissions:{projects:[target.id],run_from:[target.id]}});
  await save(target.id,{...child,permissions:{projects:[project],run_from:[project]},
    steps:[{run:'edge-parent',project}]});
  const cycle = await finish(await start());
  assert.equal(cycle.status,'failed'); assert.equal(cycle.error?.kind,'permission');
  assert(/cycle/i.test(cycle.error.message));
  await save(target.id,{...child,steps:[{return:'destination'}]});
  assert((await cep('projects.unlink',{id:target.id})).result?.removed);
  const removed = await finish(await start());
  assert.equal(removed.status,'failed'); assert.equal(removed.error?.kind,'permission');
};
