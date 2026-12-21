// Redact an existing log in place before collection. Never read environment files.
const fs = require('node:fs');
const [file, ...paths] = process.argv.slice(2);
if (!file) throw new Error('log path required');
let text = fs.readFileSync(file, 'utf8');
for (const value of [...paths, process.env.HOME, process.env.USERPROFILE].filter(Boolean).sort((a, b) => b.length - a.length)) {
  const encoded = JSON.stringify(value).slice(1, -1);
  for (const variant of [...new Set([value, encoded])].sort((a, b) => b.length - a.length)) text = text.split(variant).join('<path>');
}
text = text.replace(/\b[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}\b/gi, '<project-id>')
  .replace(/\b(?:run|task|approval)_[a-z0-9_-]+\b/gi, '<id>')
  .replace(/chatcmpl-[\da-z_-]+/gi, '<completion-id>')
  .replace(/\b(?:\d{1,3}\.){3}\d{1,3}\b/g, '<address>')
  .replace(/(authorization[\"'\s:=]+bearer\s+)[^\s\"']+/gi, '$1<token>');
fs.writeFileSync(file, text);
