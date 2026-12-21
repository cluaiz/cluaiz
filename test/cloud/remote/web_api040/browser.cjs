// Future VM fixture: no production pages, eval, login, or downloaded user media.
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const assert = require('node:assert/strict');
const Mcp = require('./mcp.cjs');
const { execFileSync } = require('node:child_process');
const [binary, manifestPath, output] = process.argv.slice(2);
assert(binary && manifestPath && output && process.env.CLUAIZ_PORT === '8011');
assert(process.env.CLUAIZ_HOME && /cluaiz-web040\./.test(process.env.CLUAIZ_HOME));
const manifest = JSON.parse(fs.readFileSync(manifestPath));
assert(!manifest.expose.agent_browser_eval);
fs.mkdirSync(output, { recursive: false });
process.env.AGENT_BROWSER_SESSION = 'fixture040';
const hits = [];
const html = `<link rel="stylesheet" href="/style.css"><style>@font-face{font-family:fixture;src:url('/font.woff2')}body{font-family:fixture}</style>
<title>Fixture</title><button id="next" onclick="location.href='/next'">Next</button><div id="product"></div>
<img src="/image.svg"><audio preload="auto" src="/audio.wav"></audio><video preload="auto" src="/video.webm"></video>
<iframe src="/frame"></iframe><iframe src="http://127.0.0.1:8011/third-party"></iframe><script src="/script.js"></script>`;
const server = http.createServer((req, res) => {
  hits.push({ host: req.headers.host, path: req.url });
  const routes = {
    '/': ['text/html', html], '/next': ['text/html', '<p id="refund">Refund window 30 days</p>'],
    '/frame': ['text/html', 'frame'], '/third-party': ['text/html', 'third party'],
    '/style.css': ['text/css', 'body{color:black}'], '/font.woff2': ['font/woff2', 'fixture'],
    '/script.js': ['text/javascript', 'setTimeout(()=>document.querySelector("#product").innerHTML="<p class=price>Price 42</p>",50)'],
    '/image.svg': ['image/svg+xml', '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>'],
    '/audio.wav': ['audio/wav', 'fixture'], '/video.webm': ['video/webm', 'fixture'],
  };
  const [type, body] = routes[req.url] || ['text/plain', 'missing'];
  res.writeHead(routes[req.url] ? 200 : 404, { 'Content-Type': type, 'Cache-Control': 'no-store' }); res.end(body);
});
const mcp = new Mcp(binary, manifest, path.join(output, 'calls.jsonl'));
const call = (name, args) => mcp.call('agent_browser_' + name, args);
const settle = () => new Promise(resolve => setTimeout(resolve, 700));
(async () => {
  await new Promise((resolve, reject) => { server.once('error', reject); server.listen(8011, resolve); });
  await mcp.init();
  await call('open', { url: 'http://localhost:8011/' });
  await call('wait_for_selector', { selector: '#product .price', state: 'attached' });
  assert((await call('get_html', { selector: '#product' })).includes('Price 42'));
  assert((await call('get_text', { selector: 'xpath=//*[@id="product"]' })).includes('Price 42'));
  await mcp.call('agent_browser_get_html', { selector: '#missing-fixture-element' }, true);
  await call('scroll', { direction: 'down', amount: 900 });
  await call('scroll', { direction: 'up', amount: 900 });
  await call('click', { selector: '#next' });
  await call('wait_for_selector', { selector: '#refund', state: 'attached' });
  assert((await call('get_text', { selector: '#refund' })).includes('30 days'));
  await call('screenshot', { path: path.join(output, 'fixture.png'), fullPage: true });
  assert(fs.readFileSync(path.join(output, 'fixture.png')).subarray(0, 4).equals(Buffer.from([137,80,78,71])));
  const matrix = [
    ['image', '/image.svg', { resourceType: 'image' }], ['font', '/font.woff2', { resourceType: 'font' }],
    ['css', '/style.css', { resourceType: 'stylesheet' }], ['script', '/script.js', { resourceType: 'script' }],
    ['audio', '/audio.wav', { resourceType: 'media' }], ['video', '/video.webm', { resourceType: 'media' }],
    ['iframe', '/frame', {}], ['third-party', '/third-party', {}],
  ];
  const results = [];
  for (const [name, target, options] of matrix) {
    const baselineStart = hits.length;
    await call('open', { url: 'http://localhost:8011/' }); await settle();
    const start = hits.length;
    const pattern = target === '/third-party' ? 'http://127.0.0.1:8011/*' : `**${target}`;
    assert(hits.some(hit => hit.path === target), `baseline did not request ${name}`);
    const baseline = require('./browser-counts.cjs')(hits,baselineStart,start,target);
    assert(baseline > 0, `fresh baseline did not request ${name}`);
    await call('network_route', { url: pattern, abort: true, ...options });
    try {
      await call('open', { url: 'http://localhost:8011/' }); await settle();
      const actual = hits.slice(start).filter(hit => hit.path === target).length;
      assert.equal(actual, 0, `${name} downloaded despite blocking`);
      if (name === 'script') assert(!(await call('get_html', { selector: '#product' })).includes('Price 42'));
      results.push({ name, baseline_requested: true, blocked_requests: actual });
      results.at(-1).baseline_requests = baseline;
    } finally { await call('network_unroute', { url: pattern }); }
  }
  fs.writeFileSync(path.join(output, 'matrix.json'), JSON.stringify({ results, hits }, null, 2));
  console.log('browser matrix passed');
})().catch(error => { console.error(error.message); process.exitCode = 1; }).finally(async () => {
  try { await call('close'); } catch {}
  await mcp.close();
  if (server.listening) await new Promise(resolve => server.close(resolve));
  for (const file of ['calls.jsonl', 'calls.jsonl.stderr', 'matrix.json']) {
    const log = path.join(output, file);
    if (fs.existsSync(log)) execFileSync(process.execPath, [path.join(__dirname, 'redact.cjs'), log, path.resolve(output), process.env.CLUAIZ_HOME]);
  }
});
