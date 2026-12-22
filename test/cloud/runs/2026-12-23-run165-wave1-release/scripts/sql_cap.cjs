// T1 SQL again, on its own fresh home. In nodes.cjs the SQL case read `outputs.content[]` (a shape carried over from Run 164,
// where the case never ran) and expected 100 rows of fixture_items, which holds 1 row. Here: the fixture row and the row cap,
// each through a saved flow. The rule stays: exactly 100 rows with truncated true for a query with more rows.
const fs = require('node:fs'), path = require('node:path'), os = require('node:os'), assert = require('node:assert/strict');
const home = process.env.CLUAIZ_HOME, out = process.env.R165_OUT, dsn = process.env.QA040_POSTGRES_DSN;
const token = fs.readFileSync(path.join(home, 'session.token'), 'utf8').trim();
const clean = v => { let s = JSON.stringify(v, null, 2); for (const k of [token, dsn, new URL(dsn).password]) s = s.split(k).join('<secret>');
  return s.split(os.homedir()).join('/home/<user>').split(os.userInfo().username).join('<user>'); };
const cep = async (method, params = {}) => (await fetch('http://127.0.0.1:8011/v1/cep', { method: 'POST', headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
  body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }), signal: AbortSignal.timeout(120000) })).json();
(async () => {
  const p = (await cep('projects.create', { name: 'r165-sql' })).result; await cep('workspace.set', { path: p.work_dir }); await cep('tools.list');
  for (const patch of [{ enabled: true, permissions: { network: true } }, { user_settings: { CLUAIZ_SQL_DSN: dsn } }])
    assert((await cep('tools.set_settings', { kind: 'mcp', name: 'sql-database', patch })).result);
  const cache = path.join(home, 'tools/mcp/sql-database/.cache/tools_list.json');
  assert(!fs.existsSync(cache), 'fresh home');
  const flow = async (name, sql) => {
    const yaml = `automation: cluaiz.automation/1\nname: ${name}\npermissions:\n  tools: [mcp:sql-database/execute_sql]\n  scopes: [exec]\nsteps:\n  - id: q\n    tool: mcp:sql-database/execute_sql\n    with:\n      sql: "${sql}"\n  - return: "\${{ steps.q.output }}"\n`;
    const saved = await cep('automations.save', { project: p.id, format: 'yaml', overwrite: true, permissions_confirmed: true, enable: true, text: yaml });
    assert(!saved.error, 'save: ' + JSON.stringify(saved.error));
    const { run_id } = (await cep('automations.run', { project: p.id, name })).result;
    for (;;) { const got = (await cep('automations.run_get', { run_id, steps: true })).result, run = got.run ?? got;
      if (['succeeded', 'failed', 'cancelled'].includes(run.status)) { fs.writeFileSync(path.join(out, name + '.json'), clean({ yaml, got })); assert.equal(run.status, 'succeeded', JSON.stringify(run.error)); return run.outputs.data.statements[0]; }
      await new Promise(r => setTimeout(r, 300)); }
  };
  const row = await flow('sql-fixture-rows', 'SELECT id, label FROM fixture_items ORDER BY id');
  assert(row.rows.length >= 1 && row.rows[0].label.startsWith('fixture040'), 'fixture row'); console.log('PASS fixture rows', row.rows.length);
  const cap = await flow('sql-row-cap', 'SELECT g AS n FROM generate_series(1, 150) AS g');
  console.log('cap rows', cap.rows.length, 'truncated', cap.truncated);
  assert(cap.rows.length === 100 && cap.truncated === true, 'row cap'); console.log('PASS row cap');
})().catch(e => { console.error('FAIL', e.message); process.exitCode = 1; });
