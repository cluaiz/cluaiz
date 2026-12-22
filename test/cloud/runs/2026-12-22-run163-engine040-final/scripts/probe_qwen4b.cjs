const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

const webApiDir = '/home/<user>/r163/engine/test/cloud/remote/web_api040';
const home = process.env.CLUAIZ_HOME;
const out = process.env.QA040_PROBE_OUT;
const model = process.env.QA040_MODEL || 'qwen3.5-4b-gguf-Q4_K_M';
fs.mkdirSync(out, { recursive: true });
const token = fs.readFileSync(path.join(home, 'session.token'), 'utf8').trim();
const streamMod = require(path.join(webApiDir, 'stream.cjs'));
const refundRun = require(path.join(webApiDir, 'refund.cjs'));

let seq = 0;
function save(label, value) {
  let text = JSON.stringify(value, null, 2);
  text = text.split(token).join('<token>').split(home).join('<test-home>');
  fs.writeFileSync(path.join(out, `${++seq}-${label}.json`), text);
}

async function post(route, payload, label) {
  const response = await fetch(`http://127.0.0.1:8011/v1/${route}`, {
    method: 'POST',
    headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(600000),
  });
  const reply = payload.stream && response.headers.get('content-type')?.includes('text/event-stream')
    ? await streamMod.read(response.body)
    : await response.json();
  if (label && !label.startsWith('pending') && !label.startsWith('refund-pending')) {
    save(label, { input: payload, http_status: response.status, reply });
  }
  return reply;
}
const cep = (method, params, label) => post('cep', { jsonrpc: '2.0', id: 1, method, params }, label);

(async () => {
  const models = (await cep('models.list', {})).result;
  assert(models.some(m => m.id === model), `model ${model} not installed`);
  console.log('MODEL_FOUND:', model);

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
        const answer = await cep('approvals.approve', { approval_id: item.id }, 'iana-approve');
        assert.equal(answer.result?.approval?.status, 'approved');
        approvedIds.add(item.id);
      }
      await new Promise(resolve => setTimeout(resolve, 1000));
    }
  })();

  let reply;
  try {
    reply = await post('chat/completions', {
      model, temperature: 0, think_mode: 'off', max_steps: 4, max_tokens: 260, tool_search: true,
      messages: [{ role: 'user', content: 'Call installed web_crawl with exactly {"crawl_url":"https://www.iana.org/","max_pages":2,"depth":1}. Report both page titles and their URLs from the returned data.' }],
    }, 'iana-model');
  } finally {
    stop = true;
    await watcher;
  }
  assert(!reply.error && approvedIds.size, `IANA failed: error=${JSON.stringify(reply.error)} approved=${approvedIds.size}`);
  const content = reply.choices?.[0]?.message?.content || '';
  assert(content.includes('Internet Assigned Numbers Authority') && content.includes('About us'), `missing titles in: ${content}`);
  assert(content.includes('https://www.iana.org/about'), `missing url in: ${content}`);
  assert(!/timeout|denied/i.test(content));
  console.log('IANA_PASS');

  await refundRun({ cep, post, model, fixture: process.env.QA040_REFUND_FIXTURE });
  console.log('REFUND_PASS');
})().catch(e => {
  console.error('PROBE_MODEL_FAIL:', e.stack || e.message);
  process.exitCode = 1;
});
