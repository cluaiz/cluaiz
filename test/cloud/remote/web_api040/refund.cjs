// Find and open a synthetic refund page. Fixture URLs/data are supplied by the test operator in
// QA040_REFUND_FIXTURE: {"seed":"https://.../","url":"https://.../refund","phrase":"30 days"}, two
// text/html pages on one public https origin, the seed linking to the policy page.
//
// No built-in fixture: web_discover and web_fetch refuse plain http and local or private addresses
// (agents/src/plugins/net.rs, check_target), so a server started by this script cannot be reached
// without weakening that guard. The public echo used before stopped working: httpbingo.org/base64
// answers HTTP 400 for unpadded base64url and HTML-escapes a text/html body (no links for
// web_discover); httpbin.org/base64 answers text/plain (Run 163 probes/qwen35-4b/httpbingo_curl.log,
// Run 164 results/t2/journals/00-r163-httpbingo-refund-check.json).
const assert = require('node:assert/strict');
function validate(raw) {
  assert(raw !== undefined && raw !== '', 'QA040_REFUND_FIXTURE is required: {"seed","url","phrase"} on one public https origin');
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
  // The fixture itself first, so a broken fixture is never reported as a model failure
  const seen = await cep('tools.call', { kind:'plugin', name:'web-search', fn:'web_discover', input:{discover_url:fixture.seed} }, 'refund-seed-control');
  assert.equal(seen.result?.status, 'success', 'fixture seed page could not be discovered');
  assert(seen.result.links?.some(link => link.url === fixture.url), 'fixture seed page does not link to the policy page');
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
