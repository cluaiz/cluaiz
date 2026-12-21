const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { EventEmitter } = require('node:events');
const { spawnSync } = require('node:child_process');
const tools = process.env.QA040_TOOLS;
if (!tools) throw new Error('Set QA040_TOOLS to the source Tools checkout');
const read = id => JSON.parse(fs.readFileSync(path.join(tools, 'mcp', id, 'package.json'), 'utf8'));
const launcher = fs.readFileSync(path.join(tools, 'mcp/sql-database/launch.cjs'), 'utf8').replace(/\r\n/g, '\n');

test('fixture DSNs reject routing overrides, remote hosts and owner databases without leaking values', () => {
  const validate = require('./db-fixture.cjs');
  assert.equal(validate('postgres://fixture040:synthetic@localhost/fixture040', 'postgres'), 'postgres://fixture040:synthetic@localhost/fixture040');
  assert.equal(validate('mongodb://fixture040:synthetic@localhost/fixture040', 'mongodb'), 'mongodb://fixture040:synthetic@localhost/fixture040?directConnection=true');
  assert.equal(validate('mongodb://fixture040:synthetic@localhost/fixture040?', 'mongodb'), 'mongodb://fixture040:synthetic@localhost/fixture040?directConnection=true');
  for (const raw of ['postgres://fixture040:synthetic@localhost/fixture040?host=remote.invalid',
    'postgres://fixture040:synthetic@remote.invalid/fixture040',
    'postgres://owner:synthetic@localhost/fixture040',
    'postgres://fixture040:synthetic@localhost/owner',
    'mongodb://fixture040:synthetic@localhost/fixture040?replicaSet=private',
    'mongodb+srv://fixture040:synthetic@localhost/fixture040',
    'postgres://fixture040%ZZ:synthetic@localhost/fixture040',
    'postgres://fixture040:p%ZZ@localhost/fixture040', 'private-invalid']) {
    assert.throws(() => validate(raw, raw.startsWith('mongodb') ? 'mongodb' : 'postgres'), error => {
      assert(!error.message.includes('synthetic'));
      assert(!error.message.includes('private'));
      assert(!error.message.includes('remote.invalid'));
      return true;
    });
  }
});

function run(dsn, platform = 'linux', tmp = '/isolated fixture', write = false, writeDsn = dsn) {
  const events = new EventEmitter();
  const child = new EventEmitter();
  child.pid = 12345;
  const state = { writes: [], removed: [], errors: '', resumed: false };
  child.stderr = { resume() { state.resumed = true; } };
  Object.assign(events, { env: { CLUAIZ_SQL_DSN: dsn, CLUAIZ_SQL_WRITE_DSN: writeDsn }, platform,
    argv: write ? ['node','--approved-writes'] : ['node'],
    kill(pid, signal) { state.killed = { pid, signal }; },
    stderr: { write(text) { state.errors += text; } } });
  const fakeFs = {
    mkdtempSync(prefix) { return prefix + 'generated'; },
    chmodSync(dir, mode) { state.dirMode = mode; },
    writeFileSync(file, text, options) { state.writes.push({ file, text, options }); },
    rmSync(dir, options) { state.removed.push({ dir, options }); }
  };
  const modules = { 'node:fs': fakeFs, 'node:os': { tmpdir: () => tmp }, 'node:path': path.posix,
    'node:child_process': {
      spawn(command, args, options) { state.spawn = { command, args, options }; return child; },
      execFileSync(command, args, options) { state.treeKill = { command, args, options }; }
    } };
  vm.runInNewContext(launcher, { require: name => { assert(name in modules); return modules[name]; }, process: events, URL });
  return { state, events, child };
}

test('SQL installed manifests embed exact launcher and expose only SQL input', () => {
  const m = read('sql-database');
  assert.equal(m.execution.command, 'node');
  assert.deepEqual(m.execution.args, ['-e', launcher]);
  assert.deepEqual(m.versions[m.latest_version].args, m.execution.args);
  assert.deepEqual(m.expose, { execute_sql: ['sql'] });
  assert.equal(m.permissions.network.allow, false);
});

test('SQL write mode requires its separate setting and generates the explicit write config', () => {
  const readDsn = 'postgres://read-account:synthetic-read@fixture.invalid/fixture';
  const writeDsn = 'postgres://write-account:synthetic-write@fixture.invalid/fixture';
  const { state } = run(readDsn, 'linux', '/isolated fixture', true, writeDsn);
  assert.equal(state.writes.length, 1);
  assert(state.writes[0].text.includes('readonly = false'));
  assert(state.writes[0].text.includes('dsn = "${CLUAIZ_SQL_WRITE_DSN}"'));
  assert(!state.writes[0].text.includes(writeDsn));
  const missing = run(readDsn, 'linux', '/isolated fixture', true, null);
  assert.equal(missing.state.spawn, undefined);
  assert.equal(missing.events.exitCode, 1);
});

test('SQL launcher fixes readonly config without writing credentials, cleans after close', () => {
  for (const scheme of ['postgres', 'postgresql', 'mysql']) {
    const secret = `${scheme}://fixture:synthetic-password@db.invalid/fixture`;
    const { state, child, events } = run(secret);
    assert.equal(state.writes.length, 1);
    const config = state.writes[0];
    for (const setting of ['dsn = "${CLUAIZ_SQL_DSN}"', 'readonly = true', 'max_rows = 100', 'query_timeout = 5', 'connection_timeout = 5']) assert(config.text.includes(setting));
    assert(!config.text.includes(secret));
    assert.equal(config.options.mode, 0o600);
    assert.equal(state.dirMode, 0o700);
    assert.deepEqual(Array.from(state.spawn.args).slice(0, 5), ['-y', '@bytebase/dbhub@2.3.0', '--transport', 'stdio', '--config']);
    assert.equal(state.spawn.options.env.CLUAIZ_SQL_DSN, secret);
    assert.equal(state.spawn.options.shell, false);
    assert(state.resumed);
    assert.equal(state.spawn.options.detached, true);
    events.emit('SIGTERM'); assert.deepEqual(state.killed, { pid: -12345, signal: 'SIGTERM' });
    child.emit('close', 0); assert.equal(events.exitCode, 0);
    assert.equal(state.removed.length, 1);
    events.emit('exit'); assert.equal(state.removed.length, 1);
  }
});

test('SQL launcher rejects missing or unsupported DSNs without spawning or printing them', () => {
  for (const dsn of [undefined, '', 'invalid-private-setting', 'https://secret.invalid', 'sqlite://secret.invalid/db']) {
    const { state, events } = run(dsn);
    assert.equal(state.spawn, undefined);
    assert.equal(state.writes.length, 0);
    assert.equal(events.exitCode, 1);
    assert(!state.errors.includes('secret.invalid'));
    assert(!state.errors.includes('invalid-private-setting'));
  }
});

test('SQL Windows shell receives a quoted generated path, unsafe expansion is rejected', () => {
  const { state, events } = run('mysql://fixture.invalid/fixture', 'win32');
  assert.equal(state.spawn.options.shell, true);
  assert(state.spawn.args.at(-1).startsWith('"'));
  events.emit('SIGINT');
  assert.equal(state.treeKill.command, 'taskkill');
  assert.deepEqual(Array.from(state.treeKill.args), ['/PID', '12345', '/T', '/F']);
  assert.equal(state.treeKill.options.timeout, 5000);
  for (const tmp of ['/tmp/%EXPANSION%', '/tmp/"quote', '/tmp/new\nline']) {
    const { state, events } = run('mysql://fixture.invalid/fixture', 'win32', tmp);
    assert.equal(state.spawn, undefined); assert.equal(events.exitCode, 1);
    assert.equal(state.removed.length, 1);
  }
});

test('SQL startup failures and unsuccessful exit fail with generic diagnostics', () => {
  const { state, events, child } = run('postgres://fixture.invalid/fixture');
  child.emit('error', new Error('synthetic private startup detail'));
  assert.equal(events.exitCode, 1);
  assert(!state.errors.includes('private startup detail'));
  child.emit('close', null);
  assert.equal(events.exitCode, 1);
  assert.equal(state.removed.length, 1);
});

test('MongoDB manifest limits find and pins read-only/index/byte/deadline controls', () => {
  const m = read('mongodb');
  assert.deepEqual(Object.keys(m.expose), ['find']);
  assert.deepEqual(m.expose.find, ['connectionId', 'database', 'collection', 'filter', 'projection', 'limit', 'sort', 'responseBytesLimit']);
  const args = m.execution.args;
  assert(args.includes('mongodb-mcp-server@3.6.0'));
  for (const flag of ['--readOnly', '--indexCheck', '--disableServerSideJs']) assert(args.includes(flag));
  for (const [key, value] of [['--maxDocumentsPerQuery', '100'], ['--maxBytesPerQuery', '65536'], ['--timeoutMs', '5000'], ['--queryCountTimeoutMs', '1000']]) assert.equal(args[args.indexOf(key) + 1], value);
  assert.deepEqual(m.versions[m.latest_version].args, args);
  assert.equal(m.permissions.network.allow, false);
});

test('write packages use explicit SQL mode or bounded Mongo insert inputs', () => {
  const sql = read('sql-database-write');
  assert.deepEqual(sql.expose,{execute_sql:['sql']});
  assert.deepEqual(sql.execution.args,['-e',launcher,'--','--approved-writes']);
  assert.deepEqual(Object.keys(sql.env),['CLUAIZ_SQL_WRITE_DSN','CLUAIZ_DATABASE_PROJECT']);
  const mongo = read('mongodb-write');
  assert.deepEqual(mongo.expose,{'insert-many':['connectionId','database','collection','documents']});
  assert(mongo.execution.args.includes('mongodb-mcp-server@3.6.0'));
  assert(!mongo.execution.args.includes('--readOnly'));
  for (const manifest of [sql,mongo]) {
    assert.equal(manifest.env.CLUAIZ_DATABASE_PROJECT.need,'required');
    assert.equal(manifest.permissions.network.allow,false);
    assert.deepEqual(manifest.versions[manifest.latest_version].args,manifest.execution.args);
  }
});

test('database build preflight requires all six fixture settings and hides invalid values', () => {
  const env = {...process.env};
  for (const [kind,scheme] of [['POSTGRES','postgres'],['MYSQL','mysql'],['MONGODB','mongodb']]) {
    for (const suffix of ['DSN','WRITE_DSN']) env[`QA040_${kind}_${suffix}`]=`${scheme}://fixture040:synthetic-password@localhost/fixture040`;
  }
  const command = [path.join(__dirname,'db-fixture.cjs')];
  assert.equal(spawnSync(process.execPath,command,{env}).status,0);
  for (const value of ['',env.QA040_POSTGRES_DSN+'?host=remote.invalid']) {
    const result = spawnSync(process.execPath,command,{env:{...env,QA040_POSTGRES_WRITE_DSN:value},encoding:'utf8'});
    assert.equal(result.status,2);
    assert(!result.stderr.includes('synthetic-password'));
    assert(!result.stderr.includes('remote.invalid'));
  }
});

test('write discovery schemas match their restricted inputs without starting a connector',()=>{
  for (const name of ['sql-database-write','mongodb-write']) {
    const manifest = read(name);
    assert.equal(manifest.tools.length,1);
    const tool = manifest.tools[0];
    assert.deepEqual(tool.parameters,tool.inputSchema,'registry and MCP schema projections must agree');
    assert.deepEqual(Object.keys(tool.inputSchema.properties),manifest.expose[tool.name]);
    assert.deepEqual(tool.inputSchema.required,manifest.expose[tool.name]);
    assert.equal(tool.inputSchema.additionalProperties,false);
    assert.equal(tool.annotations.readOnlyHint,false);
  }
});
