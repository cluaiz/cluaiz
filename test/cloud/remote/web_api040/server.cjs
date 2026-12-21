// Run the actual cmd build once. Owns only this child process and isolated test home.
const fs = require('node:fs');
const path = require('node:path');
const { spawn, execFileSync } = require('node:child_process');
const assert = require('node:assert/strict');
const [binary] = process.argv.slice(2);
assert(binary && process.env.CLUAIZ_PORT === '8011');
const home = process.env.CLUAIZ_HOME;
assert(home && path.basename(home).startsWith('cluaiz-web040.'));
const output = process.env.QA040_RESULTS;
assert(output && !fs.existsSync(path.join(output, 'server.log')));
execFileSync(binary, ['permission', 'port', '8011'], { cwd: home, stdio: 'pipe' });
const log = fs.createWriteStream(path.join(output, 'server.log'), { flags: 'wx' });
const child = spawn(binary, ['serve'], { cwd: home, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
child.stdout.pipe(log, { end: false }); child.stderr.pipe(log, { end: false });
const closed = new Promise(resolve => child.once("close", resolve));
const failed = new Promise((_, reject) => {
  child.once('error', reject); child.once('exit', () => reject(new Error('Engine exited before checks completed')));
});
// Attach rejection handler immediately while readiness is being polled.
failed.catch(() => {});
async function ready() {
  for (let i = 0; i < 120; i++) {
    if (child.exitCode !== null) throw new Error('Engine did not start');
    try {
      const token = fs.readFileSync(path.join(home, 'session.token'), 'utf8').trim();
      const response = await fetch('http://127.0.0.1:8011/v1/cep', { method: 'POST',
        headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'rpc.discover', params: {} }), signal: AbortSignal.timeout(2000) });
      if (response.ok && (await response.json()).result) return;
    } catch {}
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  throw new Error('Engine readiness deadline exceeded');
}
let client;
const runClient = () => new Promise((resolve, reject) => {
  client = spawn(process.execPath, [path.join(__dirname, 'installed.cjs')], { cwd: home, stdio: 'inherit' });
  client.once('error', reject); client.once('exit', code => code === 0 ? resolve() : reject(new Error('Installed client failed')));
});
(async () => { await Promise.race([ready(), failed]); await Promise.race([runClient(), failed]); })()
  .catch(error => { console.error(error.message); process.exitCode = 1; })
  .finally(async () => {
    if (client && client.exitCode === null) client.kill('SIGTERM');
    child.kill('SIGTERM');
    const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
    await closed;
    clearTimeout(timer);
    await new Promise(resolve => log.end(resolve));
    execFileSync(process.execPath, [path.join(__dirname, "redact.cjs"), path.join(output, "server.log"), home, path.resolve(path.dirname(binary), "../..")]);
  });
