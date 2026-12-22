const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

test('redaction removes machine paths, generated identities and bearer values', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-redact-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const log = path.join(root, 'output.log');
  const fakeId = ['01234567','89ab','cdef','0123','456789abcdef'].join('-');
  const windowsPath = 'C:\\fixture-owner\\work';
  fs.writeFileSync(log, `${JSON.stringify({path:windowsPath})} ${root}/file ${fakeId} run_example task_example chatcmpl-example 192.0.2.1 Authorization: Bearer synthetic-value`);
  execFileSync(process.execPath, [path.join(__dirname, 'redact.cjs'), log, root, windowsPath]);
  const text = fs.readFileSync(log, 'utf8');
  for (const raw of [root, fakeId, 'run_example', 'task_example', 'chatcmpl-example', '192.0.2.1', 'synthetic-value']) assert(!text.includes(raw));
  assert(!text.includes('fixture-owner'));
  assert(text.includes('<token>'));
});

test('source manifest includes new source and excludes runtime and key files', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-sources-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const engine = path.join(root, 'engine');
  const tools = path.join(root, 'tools');
  for (const repo of [engine, tools]) { fs.mkdirSync(repo); execFileSync('git', ['init', '--quiet', repo]); }
  fs.mkdirSync(path.join(engine, 'automation', 'host', 'src'), { recursive: true });
  fs.writeFileSync(path.join(engine, 'automation', 'host', 'src', 'new.rs'), 'pub fn actual_source() {}');
  fs.writeFileSync(path.join(engine, 'session.token'), 'private-fixture');
  fs.writeFileSync(path.join(engine, 'service-key.json'), 'private-fixture');
  const output = path.join(root, 'manifest.json');
  execFileSync(process.execPath, [path.join(__dirname, 'sources.cjs'), engine, tools, output]);
  const manifest = JSON.parse(fs.readFileSync(output));
  assert.equal(manifest.length, 1);
  assert.equal(manifest[0].path, 'automation/host/src/new.rs');
  assert.match(manifest[0].sha256, /^[a-f0-9]{64}$/);
});

test('browser allowlist names and input fields exist in the pinned upstream schema', () => {
  const engine = path.resolve(__dirname, '../../../..');
  const tools = path.resolve(engine, '../cluaiz-tools');
  const manifest = JSON.parse(fs.readFileSync(path.join(tools, 'mcp/browser/package.json')));
  const pinned = JSON.parse(fs.readFileSync(path.join(engine, 'test/cloud/runs/2026-12-21-run153-local-web-api/results/browser-pinned-tools.json')));
  for (const [name, fields] of Object.entries(manifest.expose)) {
    const tool = pinned.result.tools.find(tool => tool.name === name);
    assert(tool, name);
    for (const field of fields) assert(Object.hasOwn(tool.inputSchema.properties, field), `${name}.${field}`);
  }
  assert(!Object.hasOwn(manifest.expose, 'agent_browser_eval'));
  assert.deepEqual(manifest.expose.agent_browser_get_html, ['selector']);
});

test('connector provenance hashes both new manifests and the exact launcher', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-connectors-source-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const engine = path.join(root, 'engine');
  const tools = path.join(root, 'tools');
  for (const repo of [engine, tools]) { fs.mkdirSync(repo); execFileSync('git', ['init', '--quiet', repo]); }
  for (const id of ['mongodb', 'sql-database']) {
    const dir = path.join(tools, 'mcp', id); fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(dir, 'package.json'), JSON.stringify({ id }));
    fs.writeFileSync(path.join(dir, 'saved-key.json'), 'private-fixture');
  }
  fs.writeFileSync(path.join(tools, 'mcp', 'sql-database', 'launch.cjs'), 'actual fixture source');
  const output = path.join(root, 'manifest.json');
  execFileSync(process.execPath, [path.join(__dirname, 'sources.cjs'), engine, tools, output]);
  const manifest = JSON.parse(fs.readFileSync(output));
  assert.equal(manifest.length, 3);
  for (const file of ['mcp/mongodb/package.json', 'mcp/sql-database/package.json', 'mcp/sql-database/launch.cjs']) {
    assert(manifest.some(item => item.repo === 'tools' && item.path === file && /^[a-f0-9]{64}$/.test(item.sha256)));
  }
  assert(!JSON.stringify(manifest).includes('saved-key'));
});

test('write connector source inputs are included without credential files', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-write-source-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const engine = path.join(root, 'engine'); const tools = path.join(root, 'tools');
  for (const repo of [engine,tools]) { fs.mkdirSync(repo); execFileSync('git',['init','--quiet',repo]); }
  for (const id of ['sql-database-write','mongodb-write']) {
    const dir = path.join(tools,'mcp',id); fs.mkdirSync(dir,{recursive:true});
    fs.writeFileSync(path.join(dir,'package.json'),JSON.stringify({id}));
    fs.writeFileSync(path.join(dir,'tool_settings.json'),'private-fixture');
  }
  const output = path.join(root,'manifest.json');
  execFileSync(process.execPath,[path.join(__dirname,'sources.cjs'),engine,tools,output]);
  const manifest = JSON.parse(fs.readFileSync(output));
  assert.equal(manifest.length,2);
  for (const id of ['sql-database-write','mongodb-write']) assert(manifest.some(item=>item.path===`mcp/${id}/package.json`));
  assert(!JSON.stringify(manifest).includes('tool_settings'));
});

test('refund fixture approval policy permits only its bounded synthetic reads', () => {
  const { validate, allowed } = require('./refund.cjs');
  // No built-in fixture any more: a missing one stops the run before the model is asked
  assert.throws(()=>validate(), /QA040_REFUND_FIXTURE is required/);
  assert.throws(()=>validate(''), /QA040_REFUND_FIXTURE is required/);
  const fixture = validate({seed:'https://fixture.test/',url:'https://fixture.test/refund',phrase:'30 days'});
  assert(allowed({discover_url:fixture.seed},fixture));
  assert(allowed({url:fixture.url,max_chars:5000},fixture));
  for (const args of [{url:'https://other.test/'},{url:fixture.url,method:'POST'},
    {url:fixture.url,max_chars:5001},{url:fixture.url,max_chars:1.5},{query:'search elsewhere'},null]) {
    assert.equal(allowed(args,fixture),false);
  }
  assert.throws(()=>validate({...fixture,url:'https://other.test/refund'}));
  assert.throws(()=>validate({...fixture,seed:'http://fixture.test/'}));
  assert.throws(()=>validate({...fixture,url:'https://owner:secret@fixture.test/refund'}));
});
