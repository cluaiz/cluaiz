// Find and open a synthetic refund page. Fixture URLs/data are supplied by the test operator.
const assert = require('node:assert/strict');
function defaultFixture() {
  // Stateless GET echo documented at https://httpbingo.org/ (base64 + content-type).
  const page = html => `https://httpbingo.org/base64/${Buffer.from(html).toString('base64url')}?content-type=text%2Fhtml`;
  const url = page('<title>Synthetic refund policy</title><p>Unused fixture orders can be refunded within 30 days.</p>');
  const seed = page(`<title>Synthetic shop</title><a href="${url}">Refund policy</a><a href="/status/200">Other information</a>`);
  return {seed,url,phrase:'30 days'};
}
function validate(raw) {
  if (raw === undefined || raw === '') raw = defaultFixture();
  const fixture = typeof raw === 'string' ? JSON.parse(raw) : raw;
  assert(fixture && Object.keys(fixture).sort().join(',') === 'phrase,seed,url');
  const seed = new URL(fixture.seed), page = new URL(fixture.url);
  for (const url of [seed, page]) assert(url.protocol === 'https:' && !url.username && !url.password && !url.hash && url.href.length <= 2048);
  assert(seed.origin === page.origin && seed.href !== page.href);
  assert(typeof fixture.phrase === 'string' && fixture.phrase.trim() && fixture.phrase.length <= 120);
  return { seed: seed.href, url: page.href, phrase: fixture.phrase };
}
function allowed(args, fixture) {
  if (!args || typeof args !== 'object' || Array.isArray(args)) return false;
  if (args.discover_url === fixture.seed && Object.keys(args).length === 1) return true;
  if (![fixture.seed, fixture.url].includes(args.url)) return false;
  if (Object.keys(args).some(key => !['url', 'max_chars', 'format'].includes(key))) return false;
  return (args.format === undefined || args.format === 'text')
    && (args.max_chars === undefined || Number.isInteger(args.max_chars) && args.max_chars > 0 && args.max_chars <= 5000);
}
async function run({ cep, post, model, fixture: raw }) {
  const fixture = validate(raw);
  const control = await cep('tools.call', { kind:'plugin', name:'web-search', fn:'web_fetch', input:{url:fixture.url,max_chars:5000} }, 'refund-control');
  assert.equal(control.result?.status, 'success');
  assert.equal(control.result?.truncated, false);
  assert(control.result.content.includes(fixture.phrase), 'fixture policy text did not match control');
  let stop = false;
  let approvedPolicyAttempt = false;
  let count = 0;
  const approved = new Set();
  const watcher = (async () => {
    while (!stop) {
      const pending = (await cep('approvals.list', {}, 'refund-pending')).result.pending;
      for (const item of pending) {
        if (item.principal !== 'agent' || item.method !== 'plugin:web-search' || approved.has(item.id)) continue;
        const args = JSON.parse(item.target);
        if (!allowed(args, fixture)) continue;
        assert(++count <= 6, 'model exceeded bounded fixture approvals');
        const answer = await cep('approvals.approve', { approval_id:item.id }, 'refund-approved');
        assert.equal(answer.result?.approval?.status, 'approved');
        approved.add(item.id);
        if (args.url === fixture.url) approvedPolicyAttempt = true;
      }
      await new Promise(resolve => setTimeout(resolve, 1000));
    }
  })();
  let reply;
  try {
    const answer = post('chat/completions', {model,stream:true,temperature:0,think_mode:'off',max_steps:6,max_tokens:300,tool_search:true,
      messages:[{role:'user',content:`Find the refund policy starting at ${fixture.seed}. Use web_discover and web_fetch. Open the actual policy page before answering. Report its URL and refund window from the page. Do not guess.`}]}, 'refund-model');
    reply = await Promise.race([answer, watcher]);
  } finally { stop = true; await watcher; }
  assert(reply && !reply.error && approvedPolicyAttempt, 'model did not attempt the approved policy fetch');
  assert(require('./stream.cjs').readPolicy(reply,fixture), 'no successful policy tool output in this model stream');
  const content = reply.choices?.[0]?.message?.content || '';
  assert(content.includes(fixture.url) && content.includes(fixture.phrase));
  assert(!/timeout|denied/i.test(content));
}
module.exports = run;
module.exports.validate = validate;
module.exports.allowed = allowed;
if (require.main === module) validate(process.argv[2]);
