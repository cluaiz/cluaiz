// Current installed host, approvals, echo uploads and model crawl. Never send real records.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
let project = process.argv[2] || "";
const out = process.env.QA040_RESULTS;
assert(out && process.env.CLUAIZ_PORT === '8011');
fs.mkdirSync(path.join(out, 'installed'), { recursive: false });
const token = fs.readFileSync('session.token', 'utf8').trim();
assert(token);
const sentinel = crypto.randomBytes(24).toString('hex');
const secrets = new Set([token,sentinel]);
const protect = value => { if (value) secrets.add(value); };
const mask = text => require('./secrets.cjs')(text,secrets);
let sequence = 0;
const identities = new Set(project ? [project] : []);
function remember(value) {
  if (!value || typeof value !== "object") return;
  for (const [key, item] of Object.entries(value)) {
    if (["project", "project_id", "run_id", "task_id", "session_id", "approval_id"].includes(key) && typeof item === "string") identities.add(item);
    remember(item);
  }
}
function save(label, value) {
  let text = JSON.stringify(value, null, 2);
  assert(!text.includes(token) && !text.includes(sentinel), 'secret present in response');
  text = mask(text);
  for (const id of [...identities].filter(Boolean).sort((a,b) => b.length-a.length)) text = text.split(id).join('<id>');
  text = text.split(process.cwd()).join('<test-home>').replace(/chatcmpl-[\da-z_-]+/gi, '<completion-id>');
  text = text.replace(/("(?:approval_id|run_id|task_id|session_id|id)"\s*:\s*")([^"\n]+)(")/g, '$1<id>$3');
  const file = path.join(out,'installed',`${++sequence}-${label}.json`);
  fs.writeFileSync(file,text);
  execFileSync(process.execPath,[path.join(__dirname,'redact.cjs'),file,process.cwd(),process.env.CLUAIZ_HOME].filter(Boolean));
}
async function post(route, payload, label) {
  const response = await fetch(`http://127.0.0.1:8011/v1/${route}`, {
    method: 'POST', headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
    body: JSON.stringify(payload), signal: AbortSignal.timeout(600000),
  });
  let reply;
  try {
    reply = payload.stream && response.headers.get("content-type")?.includes("text/event-stream")
      ? await require("./stream.cjs").read(response.body) : await response.json();
  } catch (error) {
    const input = JSON.parse(mask(JSON.stringify(payload)));
    save(label + '-stream-failed', {input,http_status:response.status,error:error.message,events:error.stream_events || [],tail:error.stream_tail || ''});
    throw error;
  }
  if (payload.method === "projects.create" && reply.result?.id) identities.add(reply.result.id);
  remember(payload); remember(reply);
  const raw = JSON.stringify(reply);
  assert(!raw.includes(token) && !raw.includes(sentinel), "secret present in response");
  assert(![...secrets].some(secret=>raw.includes(secret)), "secret present in response");
  assert(mask(raw)===raw,'encoded secret present in response');
  const safeInput = JSON.parse(mask(JSON.stringify(payload)));
  save(label, { input: safeInput, http_status: response.status, reply });
  return reply;
}
const cep = (method, params, label = method) => post('cep', { jsonrpc: '2.0', id: 1, method, params }, label);
const call = (name, fn, input, approval) => cep('tools.call', {
  kind: 'plugin', name, fn, input, ...(approval ? { _meta: { approval } } : {}),
}, `${name}-${fn}`);
async function approved(input) {
  const challenge = await call('http-request', 'http_request', input);
  assert.equal(challenge.error?.code, -32003);
  const id = challenge.error.data.approval_id;
  const answer = await cep('approvals.approve', { approval_id: id });
  assert(answer.result);
  const reply = await call('http-request', 'http_request', input, id);
  assert.equal(reply.result?.http_status, 200);
  assert.equal((await call('http-request', 'http_request', input, id)).error?.code, -32003);
  return reply.result;
}
(async () => {
  if (!project) {
    const created = await cep('projects.create', { name: 'web-api-fixture' });
    project = created.result.id;
    assert((await cep('workspace.set', { path: created.result.work_dir })).result);
    fs.writeFileSync(path.join(created.result.work_dir, 'upload.txt'), 'synthetic-upload-040');
  }
  assert((await cep('tools.list', {})).result);
  assert((await cep('tools.set_settings', { kind: 'plugin', name: 'http-request', patch: { permissions: { files: true, network: true } } })).result);
  for (const format of ['text', 'html', 'markdown', 'links', 'images', 'ids', 'classes', 'metadata']) {
    const reply = await call('web-search', 'web_fetch', { url: 'https://www.iana.org/', format });
    assert.equal(reply.result?.status, 'success');
  }
  const csv = await call('web-search', 'web_fetch', { url: 'https://www.iana.org/', format: 'csv', selector: 'a', attribute: 'href' });
  assert(csv.result?.content?.startsWith('"value"\r\n'));
  const digest = crypto.createHash('sha256').update('synthetic-upload-040').digest('hex');
  for (const mode of ['binary', 'multipart']) {
    const result = await approved({ url: 'https://httpbingo.org/anything', method: 'POST', file: {
      project_id: project, path: 'upload.txt', sha256: digest, ...(mode === 'multipart' ? { field: 'data' } : {}),
    } });
    const echoed = JSON.stringify(result);
    assert(echoed.includes('synthetic-upload-040') || echoed.includes(Buffer.from('synthetic-upload-040').toString('base64')), 'endpoint did not echo the uploaded bytes');
  }
  const ref = `connection:${project}:orders`;
  const tool = { kind: 'plugin', name: 'http-request' };
  const settings = value => cep('tools.set_settings', { ...tool, patch: { user_settings: { [ref]: value } } });
  try {
    assert((await settings(JSON.stringify({ origin: 'https://httpbingo.org', methods: ['HEAD'], kind: 'bearer', secret: sentinel }))).result);
    const listing = await cep('tools.get_settings', tool);
    assert(listing.result.user_settings.some(item => item.name === ref && item.set));
    for (const input of [{ url: 'https://httpbingo.org/anything', method: 'POST' }, { url: 'https://example.com/', method: 'HEAD' }]) {
      const denied = await call('http-request', 'http_request', { connection: ref, ...input });
      assert.equal(denied.error?.code, -32010);
      assert.equal(denied.error?.message, 'Connection does not allow this origin or method');
    }
    await require('./credential-flow.cjs')({ cep, project, connection: ref });
    await require('./query-credential.cjs')({ cep, settings, approved, call, connection: ref, sentinel, protect });
  } finally { assert((await settings('')).result); }
  for (const file of ['cep-audit.jsonl', 'config/tool_settings.json']) {
    if (fs.existsSync(file)) assert(!fs.readFileSync(file, 'utf8').includes(sentinel), 'sentinel retained after removal');
  }
  await require('./flows.cjs')({ cep, project });
  if (process.env.QA040_DB_FIXTURE_ONLY === 'fixture040') {
    await require('./database-approval.cjs')({ cep, project, protect });
  }
  const models = (await cep('models.list', {})).result;
  const model = process.env.QA040_MODEL;
  assert(model && models.some(m => m.id === model), 'configured test model must be installed');
  let stop = false;
  const approvedIds = new Set();
  const watcher = (async () => {
    while (!stop) {
      const pending = (await cep('approvals.list', {}, 'pending')).result.pending;
      for (const item of pending) {
        if (item.principal !== 'agent' || item.method !== 'plugin:web-search' || approvedIds.has(item.id)) continue;
        const args = JSON.parse(item.target);
        if (args.crawl_url !== 'https://www.iana.org/' || args.max_pages !== 2 || args.depth !== 1) continue;
        if (!Object.keys(args).every(k => ['crawl_url', 'max_pages', 'depth', 'max_chars'].includes(k))) continue;
        const answer = await cep('approvals.approve', { approval_id: item.id });
        assert.equal(answer.result?.approval?.status, 'approved');
        approvedIds.add(item.id);
      }
      await new Promise(resolve => setTimeout(resolve, 1000));
    }
  })();
  let reply;
  try {
    reply = await post('chat/completions', { model, temperature: 0, think_mode: 'off', max_steps: 4, max_tokens: 260,
      tool_search: true, messages: [{ role: 'user', content: 'Call installed web_crawl with exactly {"crawl_url":"https://www.iana.org/","max_pages":2,"depth":1}. Report both page titles and their URLs from the returned data.' }] }, 'model');
  } finally { stop = true; await watcher; }
  assert(!reply.error && approvedIds.size);
  const content = reply.choices?.[0]?.message?.content || '';
  assert(content.includes('Internet Assigned Numbers Authority') && content.includes('About us'));
  assert(content.includes('https://www.iana.org/about'));
  assert(!/timeout|denied/i.test(content));
  await require('./refund.cjs')({cep, post, model, fixture:process.env.QA040_REFUND_FIXTURE});
  console.log('installed current-artifact checks passed');
})().catch(error => { console.error(error.message); process.exitCode = 1; });
