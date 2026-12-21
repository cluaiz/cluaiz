const { spawn } = require('node:child_process');
const readline = require('node:readline');
const fs = require('node:fs');
class Mcp {
  constructor(binary, manifest, log, args = ['mcp', '--tools', 'all']) {
    this.manifest = manifest;
    this.log = log;
    this.id = 0;
    this.pending = new Map();
    this.child = spawn(binary, args, { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
    this.closed = new Promise(resolve => this.child.once('close', resolve));
    this.child.stderr.on('data', data => fs.appendFileSync(log + '.stderr', data));
    readline.createInterface({ input: this.child.stdout }).on('line', line => {
      let reply;
      try { reply = JSON.parse(line); } catch { return; }
      const item = this.pending.get(reply.id);
      if (item) { this.pending.delete(reply.id); clearTimeout(item.timer); item.resolve(reply); }
    });
    this.child.on('error', error => this.fail(error));
    this.child.on('exit', () => this.fail(new Error('MCP process exited')));
  }
  fail(error) { for (const item of this.pending.values()) { clearTimeout(item.timer); item.reject(error); } this.pending.clear(); }
  rpc(method, params) {
    return new Promise((resolve, reject) => {
      const id = ++this.id;
      const timer = setTimeout(() => { this.pending.delete(id); reject(new Error(`${method} timed out`)); }, 30000);
      this.pending.set(id, { resolve, reject, timer });
      this.child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    });
  }
  async init() {
    const reply = await this.rpc('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'fixture040', version: '1' } });
    if (reply.error) throw new Error('MCP initialization failed');
    this.child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
    const tools = [];
    let cursor;
    const cursors = new Set();
    do {
      const list = await this.rpc('tools/list', cursor ? { cursor } : {});
      if (!Array.isArray(list.result?.tools)) throw new Error('Invalid MCP tools list');
      tools.push(...list.result.tools);
      cursor = list.result.nextCursor;
      if (cursor && (cursors.has(cursor) || cursors.size >= 16)) throw new Error('MCP listing pagination loop');
      if (cursor) cursors.add(cursor);
    } while (cursor);
    for (const name of Object.keys(this.manifest.expose)) {
      if (!tools.some(tool => tool.name === name)) throw new Error(`Missing upstream action ${name}`);
    }
    return tools;
  }
  async call(name, args = {}, expectError = false) {
    const allowed = this.manifest.expose[name];
    if (!allowed || Object.keys(args).some(key => !allowed.includes(key))) throw new Error('Call outside manifest expose');
    const reply = await this.rpc('tools/call', { name, arguments: args });
    fs.appendFileSync(this.log, JSON.stringify({ name, args, reply }) + '\n');
    const failed = !!(reply.error || reply.result?.isError);
    if (expectError && !failed) throw new Error(`Expected missing-element error: ${name}`);
    if (!expectError && failed) throw new Error(`Browser action failed: ${name}`);
    return JSON.stringify(reply.result);
  }
  async close() {
    if (this.child.exitCode === null && this.child.signalCode === null) this.child.kill();
    await this.closed;
  }
}
module.exports = Mcp;
