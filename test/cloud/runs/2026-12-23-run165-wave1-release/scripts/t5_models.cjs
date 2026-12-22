// T5: a real provider model in a flow. Pages, questions and expected answers are in pass-rules.md.
const fs = require('node:fs'), path = require('node:path'), os = require('node:os'), assert = require('node:assert/strict');
const home = process.env.CLUAIZ_HOME, out = process.env.R165_OUT;
const token = fs.readFileSync(path.join(home, 'session.token'), 'utf8').trim();
const keys = [process.env.GROQ_API_KEY, process.env.GEMINI_API_KEY].filter(Boolean);
const clean = v => { let s = JSON.stringify(v, null, 2); for (const k of [token, ...keys]) s = s.split(k).join('<secret>');
  return s.split(os.homedir()).join('/home/<user>').split(os.userInfo().username).join('<user>'); };
const save = (name, v) => fs.writeFileSync(path.join(out, name + '.json'), clean(v));
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function cep(method, params = {}) {
  const r = await fetch('http://127.0.0.1:8011/v1/cep', { method: 'POST', headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }), signal: AbortSignal.timeout(120000) });
  return r.json();
}
const A = { page: 'https://www.iana.org/domains/root/db/aaa.html', expect: '2015-08-28',
  q: 'Since which date is the .aaa domain delegated ("Delegated since")? Answer with the date only, as YYYY-MM-DD.' };
const B = { page: 'https://www.iana.org/domains/root/db/museum.html', expect: '2001-10-30',
  q: 'Read https://www.iana.org/domains/root/db/museum.html with web_fetch. What is the date of the IANA Report on Establishment of the .MUSEUM Top-Level Domain? Answer with the date only, as YYYY-MM-DD.' };
const PROVIDERS = {
  groq: { url: 'https://api.groq.com/openai/v1', env: 'GROQ_API_KEY', want: ['qwen/qwen3.8-27b', 'openai/gpt-oss-120b', 'openai/gpt-oss-20b'] },
  gemini: { url: 'https://generativelanguage.googleapis.com/v1beta/openai', env: 'GEMINI_API_KEY', want: ['gemini-3.5-flash', 'gemini-3-flash', 'gemini-2.5-flash'] },
};
const flowA = (name, model) => `automation: cluaiz.automation/1
name: ${name}
permissions:
  tools:
    - plugin:web-search/web_crawl
    - plugin:web-search/web_fetch
  models:
    - ${model}
  scopes:
    - exec
steps:
  - id: crawl
    tool: plugin:web-search/web_crawl
    with:
      crawl_url: https://www.iana.org/
      depth: 1
      max_pages: 3
  - id: page
    tool: plugin:web-search/web_fetch
    with:
      url: ${A.page}
      format: text
  - id: answer
    ask: '${A.q}'
    model: ${model}
    max_tokens: 1500
    with:
      page: "\${{ steps.page.output.content }}"
  - return:
      answer: "\${{ steps.answer.output }}"
      source: ${A.page}
`;
const flowB = (name, model) => `automation: cluaiz.automation/1
name: ${name}
permissions:
  tools:
    - plugin:web-search/web_fetch
  models:
    - ${model}
  scopes:
    - exec
steps:
  - id: answer
    agent: '${B.q}'
    model: ${model}
    max_tokens: 1500
    max_turns: 4
    tools:
      - plugin:web-search/web_fetch
  - return:
      answer: "\${{ steps.answer.output }}"
`;
async function runFlow(project, name, text) {
  const saved = await cep('automations.save', { project, format: 'yaml', overwrite: true, permissions_confirmed: true, enable: true, text });
  if (saved.error) return { save_error: saved.error };
  const t0 = Date.now(), started = await cep('automations.run', { project, name });
  if (started.error) return { run_error: started.error };
  const run_id = started.result.run_id, approvals = [];
  while (Date.now() - t0 < 240000) {
    for (const item of (await cep('approvals.list')).result?.pending ?? []) if (item.principal === `automation:${project}:${run_id}` && !approvals.some(a => a.id === item.id)) {
      const r = await cep('approvals.approve', { approval_id: item.id }); approvals.push({ id: item.id, method: item.method, target: item.target, status: r.result?.approval?.status ?? r.error }); }
    const got = (await cep('automations.run_get', { run_id, steps: true })).result;
    const run = got?.run ?? got;
    if (['succeeded', 'failed', 'cancelled'].includes(run?.status)) return { latency_ms: Date.now() - t0, approvals, run, got };
    await sleep(300);
  }
  return { run_error: 'timeout after 240 s' };
}
(async () => {
  const results = [], project = (await cep('projects.create', { name: 'r165-models' })).result;
  assert((await cep('workspace.set', { path: project.work_dir })).result);
  await cep('tools.list');
  assert((await cep('tools.set_settings', { kind: 'plugin', name: 'web-search', patch: { enabled: true, permissions: { network: true } } })).result);
  for (const [f, page] of [['A', A], ['B', B]]) {
    const c = await cep('tools.call', { kind: 'plugin', name: 'web-search', fn: 'web_fetch', input: { url: page.page, format: 'text' } });
    page.control = Boolean(c.result?.content?.includes(page.expect)); save('control-' + f, { page: page.page, expect: page.expect, held: page.control, reply: c });
    console.log(`CONTROL ${f} ${page.control}`);
  }
  for (const [name, p] of Object.entries(PROVIDERS)) {
    if (process.env.R165_ONLY && process.env.R165_ONLY.split(':')[0] !== name) continue;
    if (!process.env[p.env]) { console.log(`BLOCKED ${name}: no key`); results.push({ provider: name, status: 'BLOCKED', why: 'no key' }); continue; }
    const set = await cep('providers.set', { name, base_url: p.url, api_key_env: p.env });
    const listed = await cep('providers.models', { name });
    save(`${name}-models`, { set: set.error ?? 'ok', listed });
    const ids = JSON.stringify(listed.result ?? {}).match(/"id":"[^"]+"/g)?.map(s => s.slice(6, -1).replace(/^models\//, '')) ?? [];
    const model = process.env['R165_' + name.toUpperCase() + '_MODEL'] || p.want.find(m => ids.includes(m)) || (ids.length ? null : p.want[0]);
    if (listed.error || !model) { console.log(`BLOCKED ${name}: ${clean(listed.error ?? 'no wanted model in ' + ids.length)}`); results.push({ provider: name, status: 'BLOCKED', error: listed.error, ids: ids.length }); continue; }
    for (const [f, page, make] of [['A', A, flowA], ['B', B, flowB]]) {
      if (process.env.R165_ONLY && process.env.R165_ONLY.split(':')[1] !== f) continue;
      if (!page.control) { results.push({ provider: name, flow: f, status: 'BLOCKED', why: 'control page did not hold the answer' }); continue; }
      const auto = `t5-${f.toLowerCase()}-${name}`, text = make(auto, `${name}/${model}`);
      let r;
      for (let attempt = 1; attempt <= 2; attempt++) {
        r = await runFlow(project.id, auto, text);
        save(`${name}-flow-${f}-attempt${attempt}`, { yaml: text, question: page.q, page: page.page, expect: page.expect, ...r });
        const err = JSON.stringify(r.run?.error ?? r.run_error ?? '');
        if (attempt === 1 && /rate|429|quota/i.test(err)) { const wait = Math.min(Number(err.match(/(\d+(?:\.\d+)?)\s*s/)?.[1] ?? 65) + 5, 120); console.log(`RATE_LIMIT ${name} ${f}: wait ${wait}s`); await sleep(wait * 1000); continue; }
        break;
      }
      const answer = String(r.run?.outputs?.answer ?? ''), dates = answer.match(/\d{4}-\d{2}-\d{2}/g) ?? [];
      const step = (r.got?.steps ?? r.run?.steps ?? []).find?.(s => s.id === 'answer') ?? {};
      const fetched = f === 'A' || new RegExp('museum\\.html').test(JSON.stringify(step.detail?.rounds ?? step.rounds ?? step));
      const ok = r.run?.status === 'succeeded' && dates.length > 0 && dates.every(d => d === page.expect) && fetched;
      const row = { provider: name, model, flow: f, status: ok ? 'PASS' : 'FAIL', answer, expect: page.expect, latency_ms: r.latency_ms, tokens: step.tokens, step_ms: step.ms ?? step.duration_ms,
        approvals: r.approvals?.length, error: r.save_error ?? r.run_error ?? r.run?.error };
      results.push(row); console.log(clean(row)); await sleep(5000);
    }
  }
  save('t5_summary', results);
  const bad = results.filter(r => r.status !== 'PASS').length; console.log(`T5_TOTAL pass=${results.length - bad} other=${bad}`); if (bad) process.exitCode = 1;
})().catch(e => { console.error(clean(String(e.stack ?? e))); process.exitCode = 1; });
