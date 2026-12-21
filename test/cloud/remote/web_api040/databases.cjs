// Later batch only: local-to-VM synthetic databases, no production destinations.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const Mcp = require('./mcp.cjs');
const fixtureDsn = require('./db-fixture.cjs');
const [tools, output] = process.argv.slice(2);
assert.equal(process.env.CLUAIZ_ALLOW_HEAVY_TESTS, 'authorized-test-vm');
assert.equal(process.env.QA040_DB_FIXTURE_ONLY, 'fixture040');
assert.equal(process.env.CLUAIZ_PORT, '8011');
assert(process.env.CLUAIZ_HOME && /cluaiz-web040\./.test(process.env.CLUAIZ_HOME));
assert(tools && output && !fs.existsSync(output));
const settings = ['QA040_POSTGRES_DSN', 'QA040_MYSQL_DSN', 'QA040_MONGODB_DSN'];
const credentials = settings.map((name, index) => {
  const value = process.env[name];
  assert(value, `Missing ${name}`);
  return fixtureDsn(value, ['postgres', 'mysql', 'mongodb'][index]);
});
fs.mkdirSync(output);
const checks = [];
function unpack(result) {
  const text = result.content?.find(item => item.type === 'text')?.text;
  assert(text, 'Expected JSON tool content');
  return JSON.parse(text);
}
async function run(id, label, env, cases) {
  const manifest = JSON.parse(fs.readFileSync(path.join(tools, 'mcp', id, 'package.json')));
  const previous = Object.fromEntries(Object.keys(env).map(key => [key, process.env[key]]));
  for (const [key, value] of Object.entries(env)) process.env[key] = value;
  const log = path.join(output, `${label}.jsonl`);
  const mcp = new Mcp(manifest.execution.command, manifest, log, manifest.execution.args);
  try {
    const inventory = await mcp.init();
    fs.writeFileSync(path.join(output, `${label}-schema.json`), JSON.stringify(inventory, null, 2));
    for (const [name, fields] of Object.entries(manifest.expose)) {
      const schema = inventory.find(item => item.name === name)?.inputSchema?.properties;
      assert(schema && fields.every(field => Object.hasOwn(schema, field)));
    }
    await cases(mcp);
  } finally {
    await mcp.close();
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key]; else process.env[key] = value;
    }
    for (const file of fs.readdirSync(output).filter(file => file.startsWith(label))) {
      const target = path.join(output, file);
      let text = fs.readFileSync(target, 'utf8');
      for (const dsn of credentials) {
        const url = new URL(dsn);
        for (const secret of [dsn, url.password, url.username, decodeURIComponent(url.password), decodeURIComponent(url.username)].filter(Boolean)) {
          text = text.split(secret).join('<fixture-credential>');
        }
      }
      fs.writeFileSync(target, text);
      execFileSync(process.execPath, [path.join(__dirname, 'redact.cjs'), target, tools, process.env.CLUAIZ_HOME]);
    }
  }
}
(async () => {
  for (const [index, label] of ['postgres', 'mysql'].entries()) {
    await run('sql-database', label, { CLUAIZ_SQL_DSN: credentials[index] }, async mcp => {
      const sql = label === 'postgres' ? 'SELECT generate_series(1, 101) AS id'
        : 'WITH RECURSIVE fixture(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM fixture WHERE n<101) SELECT n AS id FROM fixture';
      const result = unpack(JSON.parse(await mcp.call('execute_sql', { sql })));
      assert.equal(result.success, true);
      const statement = result.data.statements[0];
      assert.equal(statement.rows.length, 100);
      assert.equal(statement.truncated, true);
      const denied = unpack(JSON.parse(await mcp.call('execute_sql',
        { sql: 'CREATE TABLE fixture040_denied(id INTEGER)' }, true)));
      assert.equal(denied.code, 'READONLY_VIOLATION');
      checks.push({ label, rows: 100, truncated: true, deniedWrite: denied.code });
    });
  }
  await run('mongodb', 'mongodb', { MDB_MCP_CONNECTION_STRING: credentials[2] }, async mcp => {
    const result = JSON.parse(await mcp.call('find', { connectionId: 'preconfigured',
      database: 'fixture040', collection: 'fixture_items', filter: { _id: { $gte: 1, $lte: 101 } },
      projection: { _id: 1, label: 1 }, limit: 101, sort: { _id: 1 }, responseBytesLimit: 65536 }));
    assert.equal(result.structuredContent.documents.length, 100);
    assert(result.structuredContent.documents.every(item => item.label === 'fixture040'));
    assert(result.structuredContent.appliedLimits.length > 0);
    await assert.rejects(() => mcp.call('insert-one', {}), /outside manifest expose/);
    checks.push({ label: 'mongodb', rows: 100, outsideAllowlistDenied: true });
  });
})().catch(error => {
  // Tool errors can contain connection details; raw redacted replies are retained.
  checks.push({ failed: true, assertion: error.code || 'database_acceptance_failed' });
  process.exitCode = 1;
}).finally(() => fs.writeFileSync(path.join(output, 'checks.json'), JSON.stringify(checks, null, 2)));
