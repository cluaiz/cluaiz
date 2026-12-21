const test = require('node:test');
const assert = require('node:assert/strict');
const mask = require('./secrets.cjs');

test('saved envelopes scrub quoted credentials and nested MCP/stream failure evidence', () => {
  const secret = 'synthetic-"quoted"-back\\slash-हिंदी';
  const values = new Set([secret]);
  const content = JSON.stringify({password:secret});
  const envelope = {input:{dsn:secret},reply:{content:[{text:content}]},
    events:[{text:JSON.stringify({content})}],tail:content,error:'failure '+secret};
  const raw = JSON.stringify(envelope);
  const saved = mask(raw,values);
  assert.notEqual(saved,raw);
  assert.doesNotThrow(()=>JSON.parse(saved));
  const decoded = JSON.parse(saved);
  assert.equal(decoded.input.dsn,'<secret>');
  assert.equal(decoded.reply.content[0].text,'{"password":"<secret>"}');
  assert.equal(decoded.tail,'{"password":"<secret>"}');
  assert.equal(decoded.error,'failure <secret>');
  assert(!saved.includes('quoted'));
  assert(!saved.includes('back'));
  assert.equal(mask('{"status":"ok"}',values),'{"status":"ok"}');
  assert.throws(()=>assert(mask(raw,values)===raw,'encoded secret present in response'),error=>{
    assert(!error.message.includes('quoted'));
    assert(!error.message.includes('हिंदी'));
    return true;
  });
});
