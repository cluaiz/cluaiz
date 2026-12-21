// Hash tracked and new source inputs without reading runtime state or credential files.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');
const [engine, tools, output] = process.argv.slice(2);
if (!engine || !tools || !output) throw new Error('Engine, Tools and output paths required');
const manifests = [];
for (const [label, root] of [['engine', engine], ['tools', tools]]) {
  const names = execFileSync('git', ['-C', root, 'ls-files', '--cached', '--others', '--exclude-standard', '-z'], { encoding: 'utf8' }).split('\0');
  for (const name of [...new Set(names)].sort()) {
    const safe = label === 'engine'
      ? /^(?:agents|automation|api|cmd|engine|cep|context|security|models|runtime)\/.*\.(?:rs|toml)$/.test(name)
        || /^(?:Cargo\.toml|Cargo\.lock)$/.test(name)
        || /^test\/cloud\/remote\/web_api040\/[^/]+\.(?:cjs|sh)$/.test(name)
        || /^test\/cloud\/remote\/web_api040\/[^/]+\.ps1$/.test(name)
      : /^plugins\/(?:web-search|http-request)\/(?:src\/[^/]+\.rs|Cargo\.(?:toml|lock)|package\.json)$/.test(name)
        || /^mcp\/(?:browser|mongodb|sql-database)\/(?:package\.json|launch\.cjs)$/.test(name)
        || /^mcp\/(?:mongodb-write|sql-database-write)\/(?:package\.json|launch\.cjs)$/.test(name)
        || name === 'mcp/family.json';
    if (!safe) continue;
    const file = path.join(root, name);
    const stat = fs.lstatSync(file, { throwIfNoEntry: false });
    if (!stat) { manifests.push({ repo: label, path: name, removed: true }); continue; }
    if (!stat.isFile() || stat.isSymbolicLink()) throw new Error('Source input must be a regular file');
    const digest = crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
    manifests.push({ repo: label, path: name, sha256: digest });
  }
}
fs.writeFileSync(output, JSON.stringify(manifests, null, 2));
console.log(`Source hashes: ${manifests.length} files`);
