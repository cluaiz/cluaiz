// Actual installed workflow approval; only invoked by the dedicated database fixture.
const assert = require('node:assert/strict');
module.exports = async ({cep,project,writer,fn,input,label,readRows,mongo}) => {
  const name = `native-write-${label}`;
  const automation = {automation:'cluaiz.automation/1',name,
    permissions:{tools:[`mcp:${writer}/${fn}`],scopes:['exec','write']},
    steps:[{id:'write',tool:`mcp:${writer}/${fn}`,with:input},{return:'${{ steps.write.output }}'}]};
  assert((await cep('automations.save',{project,automation,permissions_confirmed:true,enable:true,overwrite:true})).result);
  const started = (await cep('automations.run',{project,name})).result;
  assert(started?.run_id);
  let approved = false;
  let approval;
  const expected = {project,tool:writer,fn,input};
  for (let n=0;n<160;n++) {
    const pending = (await cep('approvals.list',{})).result?.pending;
    assert(pending);
    for (const item of pending) {
      if (item.principal!==`automation:${project}:${started.run_id}` || item.method!==`mcp:${writer}`) continue;
      assert(!approved,'write workflow requested repeated approval');
      assert.deepEqual(JSON.parse(item.target),expected,'only the exact fixture request may be approved');
      const before = await readRows();
      if (mongo) assert.equal(before.length,0,'insert happened before owner approval');
      else assert.notEqual(before[0]?.label,input.sql.match(/SET label = '([^']+)'/)[1],'SQL changed before approval');
      approval=item.id;
      assert.equal((await cep('approvals.approve',{approval_id:approval})).result?.approval?.status,'approved');
      approved=true;
    }
    const run = (await cep('automations.run_get',{run_id:started.run_id})).result?.run;
    assert(run);
    assert(!['failed','cancelled'].includes(run.status),'native write workflow failed');
    if (run.status==='succeeded') {
      assert(approved,'native write workflow ran without exact approval');
      const rows = await readRows();
      assert.equal(rows.length,1);
      const wanted = mongo?input.documents[0].label:input.sql.match(/SET label = '([^']+)'/)[1];
      assert.equal(rows[0].label,wanted);
      // A workflow approval must not authorise a separate CEP write.
      const replay = await cep('tools.call',{kind:'mcp',name:writer,fn,input,_meta:{approval}});
      assert.equal(replay.error?.code,-32003);
      return;
    }
    await new Promise(resolve=>setTimeout(resolve,100));
  }
  throw new Error('native database workflow deadline');
};
