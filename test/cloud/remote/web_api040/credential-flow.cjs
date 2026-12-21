// Exact synthetic credential-bearing HEAD approval; no provider record is changed.
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
module.exports = async ({ cep, project, connection }) => {
  const input = { connection, method: 'HEAD', url: 'https://httpbingo.org/status/204' };
  const canonical = Object.fromEntries(Object.entries(input).sort(([a], [b]) => a.localeCompare(b)));
  const digest = crypto.createHash('sha256').update(JSON.stringify(canonical)).digest('hex').slice(0, 16);
  const target = `HEAD https://httpbingo.org/status/204 via ${connection} (0 bytes, request ${digest})`;
  const automation = { automation: 'cluaiz.automation/1', name: 'credential-fixture',
    permissions: { tools: ['plugin:http-request/http_request'], scopes: ['exec'] },
    steps: [{ id: 'read', tool: 'plugin:http-request/http_request', with: input }, { return: '${{ steps.read.output }}' }] };
  assert((await cep('automations.save', { project, automation, permissions_confirmed: true, enable: false })).result);
  const launched = await cep('automations.run', { project, name: automation.name });
  const run = launched.result?.run_id;
  assert(run);
  let approved = false;
  for (let attempt = 0; attempt < 160; attempt++) {
    const pending = (await cep('approvals.list', {}, 'credential-approvals')).result.pending;
    for (const item of pending) {
      if (item.principal !== `automation:${project}:${run}` || item.method !== 'plugin:http-request' || item.target !== target) continue;
      assert(!approved, 'request asked for a second approval');
      const decision = await cep('approvals.approve', { approval_id: item.id });
      assert.equal(decision.result?.approval?.status, 'approved');
      approved = true;
    }
    const record = (await cep('automations.run_get', { run_id: run })).result?.run;
    assert(record);
    assert(!['failed', 'cancelled'].includes(record.status), 'credential workflow failed');
    if (record.status === 'succeeded') {
      assert(approved, 'credential workflow ran without its exact approval');
      assert.equal(record.outputs.http_status, 204);
      return;
    }
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  throw new Error('credential workflow deadline exceeded');
};
