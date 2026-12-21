// Actual CEP workflow checks against the cmd server. All records belong to fixture projects.
const assert = require('node:assert/strict');
module.exports = async ({ cep, project }) => {
  const target = (await cep('projects.create', { name: 'workflow-destination' })).result;
  assert(target.id);
  const base = { automation: 'cluaiz.automation/1', name: 'same', steps: [] };
  const save = async (id, automation) => {
    const result = await cep('automations.save', { project: id, automation, permissions_confirmed: true, overwrite: true, enable: true });
    assert(result.result, 'workflow save failed');
  };
  const run = async (id, name) => {
    const launched = await cep('automations.run', { project: id, name });
    assert(launched.result?.run_id);
    for (let attempt = 0; attempt < 120; attempt++) {
      const found = await cep('automations.run_get', { run_id: launched.result.run_id });
      assert(found.result);
      const record = found.result.run;
      assert(record, 'missing run record');
      if (['succeeded', 'failed', 'cancelled'].includes(record.status)) return record;
      await new Promise(resolve => setTimeout(resolve, 500));
    }
    throw new Error('workflow completion deadline exceeded');
  };
  await save(target.id, { ...base, permissions: { run_from: [project] }, steps: [{ return: 'destination' }] });
  const source = { ...base, permissions: { projects: [target.id] }, steps: [{ id: 'child', run: 'same', project: target.id }, { return: '${{ steps.child.output }}' }] };
  const schema=(await cep('automations.schema',{})).result.schema;
  const runSchema=schema.$defs.step.oneOf.find(step=>step.title==='run');
  assert.equal(runSchema.properties.project.type,'string');
  for (const field of ['projects','run_from']) assert.equal(schema.properties.permissions.properties[field].type,'array');
  const nodes=(await cep('automations.nodes',{catalog:true})).result;
  assert(nodes.steps.find(step=>step.kind==='run').fields.includes('project'));
  const explanation=(await cep('automations.explain',{automation:source,mode:'plain'})).result;
  assert(explanation.steps.some(step=>step.text.includes(target.id)));
  assert(explanation.touches.some(text=>text.includes(target.id)));
  await save(project, source);
  const allowed = await run(project, 'same');
  assert.equal(allowed.status, 'succeeded');
  assert.equal(allowed.outputs, 'destination');
  await save(target.id, { ...base, steps: [{ return: 'destination' }] });
  const denied = await run(project, 'same');
  assert.equal(denied.status, 'failed');
  assert.equal(denied.error.kind, 'permission');
  await save(project, { ...base, steps: [{ return: 'source' }] });
  assert.equal((await run(project, 'same')).outputs, 'source');
  await require('./project-cases.cjs')({cep,project});
  const work = (await cep('projects.get',{id:project})).result?.work_dir;
  assert(work);
  const savedPath = require('node:path').join(work,'refresh-copy.txt');
  const refresh = { automation: 'cluaiz.automation/1', name: 'refresh-fixture',
    permissions: { tools: ['plugin:web-search/web_fetch'], methods:['fs.write'],folders:[work],scopes: ['exec','write'] },
    steps: [{ id: 'read', tool: 'plugin:web-search/web_fetch', with: { url: 'https://httpbingo.org/etag/fixture040', refresh: {} } },
      {if:{eq:[{var:'steps.read.output.status'},'success']},then:[{call:'fs.write',with:{path:'refresh-copy.txt',text:'${{ steps.read.output.content }}'}}]},
      { return: '${{ steps.read.output }}' }] };
  await save(project, refresh);
  const first = await run(project, refresh.name);
  assert.equal(first.status, 'succeeded');
  assert.equal(first.outputs.status, 'success');
  assert.equal(first.outputs.http_status,200);
  assert(first.outputs.refresh?.etag || first.outputs.refresh?.last_modified, 'fixture supplied no validators');
  const savedCopy = (await cep('fs.read',{path:savedPath})).result?.text;
  assert.equal(savedCopy,first.outputs.content);
  refresh.steps[0].with.refresh = first.outputs.refresh;
  refresh.on = [{ id: 'tick', every: '1m', starting: new Date(Date.now() + 3000).toISOString() }];
  await save(project, refresh);
  try {
    let scheduled;
    for (let attempt = 0; attempt < 120; attempt++) {
      const listed = await cep('automations.runs', { project, name: refresh.name });
      assert(listed.result?.runs);
      scheduled = listed.result.runs.find(r => r.trigger?.id === 'tick' && r.status === 'succeeded');
      if (scheduled) break;
      const failed = listed.result.runs.find(r => r.trigger?.id === 'tick' && r.status === 'failed');
      assert(!failed, 'scheduled refresh failed');
      await new Promise(resolve => setTimeout(resolve, 500));
    }
    assert(scheduled, 'no scheduled refresh completed');
    const details = (await cep('automations.run_get', { run_id: scheduled.run_id })).result;
    assert.equal(details.run.outputs.status, 'not_modified');
    assert.equal(details.run.outputs.http_status, 304);
    assert(!Object.hasOwn(details.run.outputs, 'content'), '304 must not replace saved content');
    assert.equal((await cep('fs.read',{path:savedPath})).result?.text,savedCopy,'304 must preserve the saved file');
  } finally { assert((await cep('automations.disable', { project, name: refresh.name, cancel_running: true })).result); }
};
