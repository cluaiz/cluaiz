const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const Mcp = require('./mcp.cjs');

// Only the fixture speaks MCP; no browser or network server starts.
const fixture = `
const readline = require('node:readline');
readline.createInterface({input:process.stdin}).on('line', line => {
  const request = JSON.parse(line);
  if (!request.id) return;
  let result;
  if (request.method === 'initialize') result = {protocolVersion:'2025-11-25',capabilities:{}};
  if (request.method === 'tools/list') result = request.params.cursor
    ? {tools:[{name:'fixture_html'}]}
    : {tools:[{name:'fixture_other'}],nextCursor:'page2'};
  if (request.method === 'tools/call') result = request.params.arguments.selector === '#missing'
    ? {isError:true,content:[{type:'text',text:'missing element'}]}
    : {content:[{type:'text',text:'fixture html'}]};
  process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:request.id,result})+'\\n');
});`;

test('MCP fixture follows cursors, restricts inputs, accepts expected errors and closes its child', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-mcp-'));
  const source = path.join(root, 'fixture.cjs');
  const log = path.join(root, 'calls.jsonl');
  fs.writeFileSync(source, fixture);
  const mcp = new Mcp(process.execPath, { expose: { fixture_html: ['selector'] } }, log, [source]);
  t.after(async () => {
    await mcp.close();
    for (const file of [source, log, log + '.stderr']) if (fs.existsSync(file)) fs.unlinkSync(file);
    fs.rmdirSync(root);
  });
  await mcp.init(); // The required tool appears only on the second page.
  assert((await mcp.call('fixture_html', {selector:'body'})).includes('fixture html'));
  await assert.rejects(mcp.call('fixture_html', {selector:'body', script:'forbidden'}), /outside manifest/);
  await assert.rejects(mcp.call('unexposed', {}), /outside manifest/);
  await mcp.call('fixture_html', {selector:'#missing'}, true);
  await assert.rejects(mcp.call('fixture_html', {selector:'body'}, true), /Expected missing-element error/);
  await mcp.close();
  assert(mcp.child.exitCode !== null || mcp.child.signalCode !== null);
});

test('MCP listing rejects repeated cursors instead of looping', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'web040-mcp-loop-'));
  const source = path.join(root, 'fixture.cjs');
  const log = path.join(root, 'calls.jsonl');
  fs.writeFileSync(source, fixture.replace("? {tools:[{name:'fixture_html'}]}", "? {tools:[{name:'fixture_html'}],nextCursor:'page2'}"));
  const mcp = new Mcp(process.execPath, {expose:{fixture_html:['selector']}}, log, [source]);
  t.after(async () => {
    await mcp.close();
    for (const file of [source, log, log + '.stderr']) if (fs.existsSync(file)) fs.unlinkSync(file);
    fs.rmdirSync(root);
  });
  await assert.rejects(mcp.init(), /pagination loop/);
});
