// T1, T2 and T6: the App's node YAML saved with automations.save and run on the release build.
// Based on Run 164 scripts/t2_real_nodes.cjs. Changed: T1 goes first on a fresh home with no warm-up call; the browser
// reads https://www.iana.org/; the sentinel is searched in every file at the end.
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
const os = require('node:os');

const home = process.env.CLUAIZ_HOME;
const out = process.env.R165_OUT;
const port = process.env.CLUAIZ_PORT || '8011';
assert(home && out && port === '8011');
fs.mkdirSync(path.join(out, 'journals'), { recursive: true });
const token = fs.readFileSync(path.join(home, 'session.token'), 'utf8').trim();
const sentinel = 'r165-sentinel-' + crypto.randomBytes(12).toString('hex');

const redactSecrets = [token, sentinel];
for (const k of ['QA040_POSTGRES_DSN', 'QA040_POSTGRES_WRITE_DSN', 'QA040_MONGODB_DSN', 'QA040_MONGODB_WRITE_DSN']) {
  const v = process.env[k];
  if (v) {
    redactSecrets.push(v);
    try { const u = new URL(v); if (u.password) redactSecrets.push(u.password, decodeURIComponent(u.password)); } catch {}
  }
}
const sanitize = text => {
  let s = String(text);
  for (const sec of redactSecrets.filter(Boolean).sort((a, b) => b.length - a.length)) s = s.split(sec).join('<secret>');
  return s.split(os.homedir()).join('/home/<user>').split(os.userInfo().username).join('<user>');
};

const saveArtifact = (name, obj) => {
  const txt = sanitize(JSON.stringify(obj, null, 2));
  assert(!txt.includes(sentinel), `sentinel leaked into ${name}`);
  fs.writeFileSync(path.join(out, 'journals', `${name}.json`), txt);
};

async function cep(method, params = {}) {
  const res = await fetch(`http://127.0.0.1:${port}/v1/cep`, {
    method: 'POST',
    headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
    signal: AbortSignal.timeout(120000),
  });
  const data = await res.json();
  assert(!JSON.stringify(data).includes(sentinel), `sentinel leaked in CEP ${method} response`);
  return data;
}

async function pollRun(runId, onPending = null, timeoutMs = 120000) {
  const deadline = Date.now() + timeoutMs;
  const seenApprovals = [];
  while (Date.now() < deadline) {
    if (onPending) {
      const pend = (await cep('approvals.list', {})).result?.pending ?? [];
      for (const item of pend) {
        assert(!JSON.stringify(item).includes(sentinel), 'sentinel leaked in approvals.list');
        if (!seenApprovals.includes(item.id) && await onPending(item, pend)) seenApprovals.push(item.id);
      }
    }
    const got = await cep('automations.run_get', { run_id: runId, steps: true });
    const run = got.result?.run ?? got.result;
    if (run && ['succeeded', 'failed', 'cancelled'].includes(run.status)) {
      return { run, got: got.result, approvalsHandled: seenApprovals };
    }
    await new Promise(r => setTimeout(r, 250));
  }
  throw new Error(`Timeout waiting for run ${runId}`);
}

const results = [];
async function runCase(name, fn) {
  const t0 = Date.now();
  try {
    const detail = await fn();
    results.push({ name, status: 'PASS', ms: Date.now() - t0, detail });
    console.log(`T2_PASS: ${name}`, JSON.stringify(detail));
  } catch (err) {
    const msg = sanitize(err && (err.stack || err.message || String(err)));
    results.push({ name, status: 'FAIL', ms: Date.now() - t0, error: msg });
    console.error(`T2_FAIL: ${name}:`, msg);
  }
}

(async () => {
  const pA = (await cep('projects.create', { name: 'r165-projA' })).result;
  assert(pA?.id && pA?.work_dir, 'projA created');
  assert((await cep('workspace.set', { path: pA.work_dir })).result, 'workspace.set projA');
  const pB = (await cep('projects.create', { name: 'r165-projB' })).result;
  assert(pB?.id && pB?.work_dir, 'projB created');

  // Discover tools and enable permissions cleanly
  const listedTools = await cep('tools.list', {});
  assert(listedTools.result, `tools.list failed: ${JSON.stringify(listedTools.error)}`);
  for (const [kind, name] of [['plugin', 'web-search'], ['plugin', 'http-request'], ['mcp', 'browser'],
    ['mcp', 'sql-database'], ['mcp', 'sql-database-write'], ['mcp', 'mongodb'], ['mcp', 'mongodb-write']]) {
    const perms = name === 'browser' ? { network: true, files: true, programs: true } : { network: true };
    const r = await cep('tools.set_settings', { kind, name, patch: { enabled: true, permissions: perms } });
    assert(r.result, `enable ${name} failed: ${JSON.stringify(r.error)}`);
  }
  assert((await cep('tools.set_settings', { kind: 'mcp', name: 'sql-database', patch: { user_settings: { CLUAIZ_SQL_DSN: process.env.QA040_POSTGRES_DSN } } })).result);
  assert((await cep('tools.set_settings', { kind: 'mcp', name: 'sql-database-write', patch: { user_settings: { CLUAIZ_SQL_WRITE_DSN: process.env.QA040_POSTGRES_WRITE_DSN, CLUAIZ_DATABASE_PROJECT: pA.id } } })).result);
  assert((await cep('tools.set_settings', { kind: 'mcp', name: 'mongodb', patch: { user_settings: { MDB_MCP_CONNECTION_STRING: process.env.QA040_MONGODB_DSN } } })).result);
  assert((await cep('tools.set_settings', { kind: 'mcp', name: 'mongodb-write', patch: { user_settings: { MDB_MCP_CONNECTION_STRING: process.env.QA040_MONGODB_WRITE_DSN, CLUAIZ_DATABASE_PROJECT: pA.id } } })).result);

  // T1 needs a home where no server has answered tools/list yet
  const cacheOf = m => path.join(home, 'tools', 'mcp', m, '.cache', 'tools_list.json');
  const snapshot = async label => {
    const tools = await cep('tools.list', {});
    const nodes = await cep('automations.nodes', {});
    const entry = {
      tools: (tools.result?.tools ?? tools.result ?? []).map?.(t => ({ id: t.id ?? t.name, kind: t.kind, fnCount: t.functions?.length })),
      nodeRefs: (nodes.result?.nodes ?? []).map(n => n.ref).filter(r => /^(plugin|mcp):/.test(r)),
      cacheFiles: ['browser', 'sql-database', 'mongodb'].filter(m => fs.existsSync(cacheOf(m))),
    };
    saveArtifact(label, entry);
    return entry;
  };
  const before = await snapshot('00a-tools-and-nodes-before-any-call');
  assert.deepEqual(before.cacheFiles, [], 'fresh home without tools_list.json');

  const webUrl = 'https://www.iana.org/';

  const saveYaml = async (proj, name, yamlText) => {
    const saved = await cep('automations.save', { project: proj, format: 'yaml', overwrite: true, permissions_confirmed: true, enable: true, text: yamlText });
    assert(!saved.error, `save ${name} failed: ${JSON.stringify(saved.error)}`);
    return saved.result;
  };

  // T1a: SQL query read on fixture040 Postgres (row cap kept)
  await runCase('sql_read_postgres', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-sql-read
permissions:
  tools:
    - mcp:sql-database/execute_sql
  scopes:
    - exec
steps:
  - id: sql_query
    tool: mcp:sql-database/execute_sql
    with:
      sql: SELECT id, label FROM fixture_items ORDER BY id
  - return: "\${{ steps.sql_query.output }}"
`;
    assert(!fs.existsSync(cacheOf('sql-database')), 'no tools_list.json before the save');
    await saveYaml(pA.id, 't2-sql-read', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-sql-read' });
    const done = await pollRun(run.result.run_id);
    saveArtifact('07-sql_read', { yaml, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    const text = done.run.outputs.content.find(c => c.type === 'text').text;
    const parsed = JSON.parse(text);
    const rows = parsed.data.statements[0].rows;
    assert(rows.length === 100 && parsed.data.statements[0].truncated === true, `expected 100 capped rows got ${rows.length}`);
    return { rows: rows.length, truncated: parsed.data.statements[0].truncated };
  });

  // T1b: MongoDB find (connectionId: preconfigured)
  await runCase('mongodb_find', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-mongo-find
permissions:
  tools:
    - mcp:mongodb/find
  scopes:
    - exec
steps:
  - id: mongodb
    tool: mcp:mongodb/find
    with:
      connectionId: preconfigured
      database: fixture040
      collection: fixture_items
      filter:
        _id:
          $gte: ""
      limit: 10
  - return: "\${{ steps.mongodb.output }}"
`;
    assert(!fs.existsSync(cacheOf('mongodb')), 'no tools_list.json before the save');
    await saveYaml(pA.id, 't2-mongo-find', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-mongo-find' });
    const done = await pollRun(run.result.run_id);
    saveArtifact('09-mongodb_find', { yaml, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert(!done.run.outputs?.isError, JSON.stringify(done.run.outputs));
    assert(JSON.stringify(done.run.outputs).includes('fixture040'), 'MongoDB fixture rows returned');
    return { ok: true };
  });

  await snapshot('00b-tools-and-nodes-after-t1');

  // T2a: Browser inside bwrap on a public page
  await runCase('browser_open_and_get_text', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-browser
permissions:
  tools:
    - mcp:browser/agent_browser_open
    - mcp:browser/agent_browser_get_text
    - mcp:browser/agent_browser_close
  scopes:
    - exec
steps:
  - id: browser
    tool: mcp:browser/agent_browser_open
    with:
      url: ${webUrl}
  - id: read_page
    tool: mcp:browser/agent_browser_get_text
    with:
      selector: body
  - id: close
    tool: mcp:browser/agent_browser_close
    with: {}
  - return: "\${{ steps.read_page.output }}"
`;
    await saveYaml(pA.id, 't2-browser', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-browser' });
    assert(run.result, `run refused: ${JSON.stringify(run.error)}`);
    const done = await pollRun(run.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${run.result.run_id}` && item.method === 'mcp:browser') {
        await cep('approvals.approve', { approval_id: item.id });
        return true;
      }
      return false;
    }, 180000);
    saveArtifact('06-browser', { yaml, ...done });
    assert(!JSON.stringify(done).includes('os error 30'), 'os error 30 in the journal');
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    const text = JSON.stringify(done.run.outputs);
    assert(text.includes('Domain Names') && text.includes('Internet Assigned Numbers Authority'), 'page text returned: ' + text.slice(0, 400));
    return { chars: text.length };
  });

  // T2.1: Read a web page (web_fetch with selector and fields)
  await runCase('web_fetch_selector_fields', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-read-page
permissions:
  tools:
    - plugin:web-search/web_fetch
  scopes:
    - exec
steps:
  - id: read_page
    tool: plugin:web-search/web_fetch
    with:
      url: ${webUrl}
      format: text
      selector: main, body
      fields:
        heading:
          selector: h2
        first_link:
          selector: a
          attribute: href
  - return: "\${{ steps.read_page.output }}"
`;
    await saveYaml(pA.id, 't2-read-page', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-read-page' });
    const done = await pollRun(run.result.run_id);
    saveArtifact('01-web_fetch', { yaml, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert.equal(done.run.outputs.status, 'success');
    assert(Array.isArray(done.run.outputs.items) && done.run.outputs.items.length >= 1, 'fields items returned');
    const txt = JSON.stringify(done.run.outputs.items);
    assert(txt.includes('heading') && txt.includes('first_link'), 'fields present');
    return { items: done.run.outputs.items.length, sample: done.run.outputs.items[0] };
  });

  // T2.2: Find links (web_discover)
  await runCase('web_discover_links', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-find-links
permissions:
  tools:
    - plugin:web-search/web_discover
  scopes:
    - exec
steps:
  - id: find_links
    tool: plugin:web-search/web_discover
    with:
      discover_url: ${webUrl}
  - return: "\${{ steps.find_links.output }}"
`;
    await saveYaml(pA.id, 't2-find-links', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-find-links' });
    const done = await pollRun(run.result.run_id);
    saveArtifact('02-web_discover', { yaml, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert(JSON.stringify(done.run.outputs).includes('https://www.iana.org/'), 'links include iana.org');
    return { count: done.run.outputs.count ?? done.run.outputs.pages?.length ?? 'ok' };
  });

  // T2.3: Crawl a site (web_crawl depth 1, max_pages 3)
  await runCase('web_crawl_bounded', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-crawl-site
permissions:
  tools:
    - plugin:web-search/web_crawl
  scopes:
    - exec
steps:
  - id: crawl_site
    tool: plugin:web-search/web_crawl
    with:
      crawl_url: ${webUrl}
      depth: 1
      max_pages: 3
  - return: "\${{ steps.crawl_site.output }}"
`;
    await saveYaml(pA.id, 't2-crawl-site', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-crawl-site' });
    const done = await pollRun(run.result.run_id);
    saveArtifact('03-web_crawl', { yaml, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    const pages = done.run.outputs.pages || [];
    assert(pages.length >= 2 && pages.length <= 3, `expected <=3 pages got ${pages.length}`);
    return { pageCount: pages.length, urls: pages.map(p => p.url) };
  });

  // T2.4: HTTP request public GET (no approval asked)
  await runCase('http_public_get', async () => {
    const yaml = `automation: cluaiz.automation/1
name: t2-http-get
permissions:
  tools:
    - plugin:http-request/http_request
  scopes:
    - exec
steps:
  - id: http_request
    tool: plugin:http-request/http_request
    with:
      method: GET
      url: https://httpbingo.org/get
  - return: "\${{ steps.http_request.output }}"
`;
    await saveYaml(pA.id, 't2-http-get', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-http-get' });
    let sawPending = false;
    const done = await pollRun(run.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${run.result.run_id}`) sawPending = true;
      return false;
    });
    saveArtifact('04-http_public_get', { yaml, sawPending, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert.equal(sawPending, false, 'public GET must not ask approval');
    assert.equal(done.run.outputs.http_status, 200);
    return { http_status: done.run.outputs.http_status, sawPending };
  });

  // T2.5: HTTP request with connection (approve 200, reject -> approval_rejected, 0 sentinel leaks)
  await runCase('http_connection_approve_deny_and_secret_hygiene', async () => {
    const ref = `connection:${pA.id}:r165bearer`;
    const payload = { origin: 'https://httpbingo.org', kind: 'bearer', methods: ['GET'], secret: sentinel };
    const saved = await cep('tools.set_settings', { kind: 'plugin', name: 'http-request', patch: { user_settings: { [ref]: JSON.stringify(payload) } } });
    assert(saved.result?.user_settings?.some(s => s.name === ref && s.set), 'connection saved and listed as set');
    const yaml = `automation: cluaiz.automation/1
name: t2-http-conn
permissions:
  tools:
    - plugin:http-request/http_request
  scopes:
    - exec
steps:
  - id: http_request
    tool: plugin:http-request/http_request
    with:
      method: GET
      url: https://httpbingo.org/bearer
      connection: ${ref}
  - return: "\${{ steps.http_request.output }}"
`;
    await saveYaml(pA.id, 't2-http-conn', yaml);

    // Run 1a: /bearer reflects the token so Engine secret-reflection protection must block returning body with code private_response (0 sentinel leaks)
    const rBearer = await cep('automations.run', { project: pA.id, name: 't2-http-conn' });
    let bearerApprovedId = null;
    const doneBearer = await pollRun(rBearer.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${rBearer.result.run_id}` && item.method === 'plugin:http-request') {
        assert((await cep('approvals.approve', { approval_id: item.id })).result?.approval?.status === 'approved');
        bearerApprovedId = item.id;
        return true;
      }
      return false;
    });
    saveArtifact('05a-http_connection_bearer_reflection', { yaml, ...doneBearer });
    assert(bearerApprovedId, 'waited for approval on /bearer');
    assert.equal(doneBearer.run.outputs?.code, 'private_response', JSON.stringify(doneBearer.run.outputs));

    // Run 1b: /status/200 reaches HTTP 200 after approval without secret reflection
    const yaml200 = yaml.replace('https://httpbingo.org/bearer', 'https://httpbingo.org/status/200').replace('name: t2-http-conn', 'name: t2-http-conn-200');
    await saveYaml(pA.id, 't2-http-conn-200', yaml200);
    const r1 = await cep('automations.run', { project: pA.id, name: 't2-http-conn-200' });
    let approvedId = null;
    const done1 = await pollRun(r1.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${r1.result.run_id}` && item.method === 'plugin:http-request') {
        assert((await cep('approvals.approve', { approval_id: item.id })).result?.approval?.status === 'approved');
        approvedId = item.id;
        return true;
      }
      return false;
    });
    saveArtifact('05b-http_connection_approve_200', { yaml: yaml200, ...done1 });
    assert(approvedId, 'waited for approval on Run 1b');
    assert.equal(done1.run.status, 'succeeded', JSON.stringify(done1.run.error));
    assert.equal(done1.run.outputs.http_status, 200);

    // Run 2: reject -> approval_rejected
    const r2 = await cep('automations.run', { project: pA.id, name: 't2-http-conn-200' });
    let rejectedId = null;
    const done2 = await pollRun(r2.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${r2.result.run_id}` && item.method === 'plugin:http-request') {
        assert((await cep('approvals.reject', { approval_id: item.id })).result?.approval?.status === 'rejected');
        rejectedId = item.id;
        return true;
      }
      return false;
    });
    saveArtifact('05c-http_connection_reject', { yaml: yaml200, ...done2 });
    assert(rejectedId, 'waited for approval on Run 2');
    assert.equal(done2.run.status, 'failed');
    assert.equal(done2.run.error?.kind, 'approval_rejected', JSON.stringify(done2.run.error));

    await cep('tools.set_settings', { kind: 'plugin', name: 'http-request', patch: { user_settings: { [ref]: '' } } });
    return { bearerReflection: doneBearer.run.outputs.code, approvedStatus: done1.run.outputs.http_status, rejectedKind: done2.run.error.kind };
  });

  // T2.8: SQL write with approval (fixture040_rw has rw = SELECT/UPDATE on fixture_items)
  await runCase('sql_write_approved', async () => {
    const tag = 'fixture040-r165-' + crypto.randomUUID().slice(0, 8);
    const yaml = `automation: cluaiz.automation/1
name: t2-sql-write
permissions:
  tools:
    - mcp:sql-database-write/execute_sql
  scopes:
    - exec
    - write
steps:
  - id: write
    tool: mcp:sql-database-write/execute_sql
    with:
      sql: UPDATE fixture_items SET label = '${tag}' WHERE id = 1
  - return: "\${{ steps.write.output }}"
`;
    await saveYaml(pA.id, 't2-sql-write', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-sql-write' });
    let approved = false;
    const done = await pollRun(run.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${run.result.run_id}` && item.method === 'mcp:sql-database-write') {
        const before = await cep('tools.call', { kind: 'mcp', name: 'sql-database', fn: 'execute_sql', input: { sql: 'SELECT id, label FROM fixture_items WHERE id = 1' } });
        assert(!JSON.stringify(before).includes(tag), 'SQL changed before approval');
        assert((await cep('approvals.approve', { approval_id: item.id })).result?.approval?.status === 'approved');
        approved = true;
        return true;
      }
      return false;
    });
    const verify = await cep('tools.call', { kind: 'mcp', name: 'sql-database', fn: 'execute_sql', input: { sql: 'SELECT id, label FROM fixture_items WHERE id = 1' } });
    saveArtifact('08-sql_write', { yaml, verify, ...done });
    assert(approved, 'SQL write waited for approval');
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert(JSON.stringify(verify).includes(tag), 'written row verified in Postgres');
    return { approved, tag };
  });

  // T2.10: MongoDB insert-many (with approval)
  await runCase('mongodb_insert_many_approved', async () => {
    const tag = 'r165-mg-' + crypto.randomUUID().slice(0, 8);
    const yaml = `automation: cluaiz.automation/1
name: t2-mongo-insert
permissions:
  tools:
    - mcp:mongodb-write/insert-many
  scopes:
    - exec
    - write
steps:
  - id: write
    tool: mcp:mongodb-write/insert-many
    with:
      connectionId: preconfigured
      database: fixture040
      collection: fixture_items
      documents:
        - _id: ${tag}
          label: ${tag}
  - return: "\${{ steps.write.output }}"
`;
    await saveYaml(pA.id, 't2-mongo-insert', yaml);
    const run = await cep('automations.run', { project: pA.id, name: 't2-mongo-insert' });
    let approved = false;
    const done = await pollRun(run.result.run_id, async item => {
      if (item.principal === `automation:${pA.id}:${run.result.run_id}` && item.method === 'mcp:mongodb-write') {
        assert((await cep('approvals.approve', { approval_id: item.id })).result?.approval?.status === 'approved');
        approved = true;
        return true;
      }
      return false;
    });
    const verify = await cep('tools.call', { kind: 'mcp', name: 'mongodb', fn: 'find', input: { connectionId: 'preconfigured', database: 'fixture040', collection: 'fixture_items', filter: { _id: tag } } });
    saveArtifact('10-mongodb_insert_many', { yaml, verify, ...done });
    assert(approved, 'MongoDB insert-many waited for approval');
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert(JSON.stringify(verify).includes(tag), 'inserted doc verified in MongoDB');
    return { approved, tag };
  });

  // T2.11: Cross-project run step (project: projB, wait: true)
  await runCase('cross_project_run_wait', async () => {
    const childYaml = `automation: cluaiz.automation/1
name: child-r165
inputs:
  who:
    type: string
outputs:
  greeting: "\${{ steps.say.output.text }}"
permissions:
  run_from:
    - ${pA.id}
steps:
  - id: say
    set:
      text: "hi \${{ inputs.who }}"
`;
    const parentYaml = `automation: cluaiz.automation/1
name: caller-r165
permissions:
  projects:
    - ${pB.id}
steps:
  - id: call_b
    run: child-r165
    project: ${pB.id}
    wait: true
    with:
      who: run165
  - return: "\${{ steps.call_b.output }}"
`;
    await saveYaml(pB.id, 'child-r165', childYaml);
    await saveYaml(pA.id, 'caller-r165', parentYaml);
    const run = await cep('automations.run', { project: pA.id, name: 'caller-r165' });
    const done = await pollRun(run.result.run_id);
    const bRuns = await cep('automations.runs', { project: pB.id, name: 'child-r165' });
    saveArtifact('11-cross_project_run', { childYaml, parentYaml, bRuns: bRuns.result, ...done });
    assert.equal(done.run.status, 'succeeded', JSON.stringify(done.run.error));
    assert.equal(done.run.outputs?.greeting, 'hi run165');
    assert((bRuns.result?.runs ?? []).some(r => r.status === 'succeeded'), 'B run recorded');
    return { outputs: done.run.outputs };
  });

  await snapshot('00c-tools-and-nodes-at-the-end');
  // The sentinel must be in no file of the home or the results (its connection was removed above)
  const hits = [];
  const scan = dir => { for (const e of fs.readdirSync(dir, { withFileTypes: true })) { const f = path.join(dir, e.name);
    if (e.isDirectory()) scan(f); else if (e.isFile() && fs.readFileSync(f).includes(sentinel)) hits.push(path.basename(f)); } };
  scan(home); scan(out);
  results.push({ name: 'sentinel_in_all_files', status: hits.length ? 'FAIL' : 'PASS', hits });
  console.log('SENTINEL_HITS=' + hits.length, hits.join(','));
  fs.writeFileSync(path.join(out, 't2_summary.json'), sanitize(JSON.stringify({ results }, null, 2)));
  const failed = results.filter(r => r.status !== 'PASS').length;
  console.log(`T2_TOTAL pass=${results.length - failed} fail=${failed}`);
  if (failed > 0) process.exitCode = 1;
})().catch(e => {
  console.error('T2_FATAL:', sanitize(e.stack || e));
  process.exitCode = 1;
});
