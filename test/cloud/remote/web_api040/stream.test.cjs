const test = require('node:test');
const assert = require('node:assert/strict');
const {read,readPolicy} = require('./stream.cjs');
async function* chunks(text) {
  const bytes = Buffer.from(text);
  for (let i=0;i<bytes.length;i+=3) yield bytes.subarray(i,i+3);
}
test('fragmented SSE retains real tool output and rejects incomplete streams', async () => {
  const fixture = {url:'https://fixture.test/refund',phrase:'30 days'};
  const tool = {category:'plugin',status:'completed',input_payload:{url:fixture.url},
    output_result:{status:'success',url:fixture.url,content:'हिंदी 30 days',truncated:false}};
  const event = {choices:[{delta:{content:'Answer',tool_result:tool}}]};
  const reply = await read(chunks(`data: ${JSON.stringify(event)}\r\n\r\ndata: [DONE]\r\n\r\n`));
  assert.equal(reply.choices[0].message.content,'Answer');
  assert(readPolicy(reply,fixture));
  await assert.rejects(read(chunks('data: {"choices":[]}\n\n')),/incomplete/);
  await assert.rejects(read(chunks('data: {"error":{"message":"failed"}}\n\n')),/reported an error/);
});
test('approval, guessed answer, failed fetch and truncated fetch cannot prove a policy read', () => {
  const fixture={url:'https://fixture.test/refund',phrase:'30 days'};
  assert.equal(readPolicy({choices:[{message:{content:'30 days'}}]},fixture),false);
  const tool={category:'plugin',status:'completed',input_payload:{url:fixture.url},
    output_result:{status:'error',url:fixture.url,content:'30 days',truncated:false}};
  assert.equal(readPolicy({tool_results:[tool]},fixture),false);
  tool.output_result.status='success'; tool.output_result.truncated=true;
  assert.equal(readPolicy({tool_results:[tool]},fixture),false);
  tool.output_result.truncated=false; tool.input_payload.url='https://fixture.test/other';
  assert.equal(readPolicy({tool_results:[tool]},fixture),false);
});

test('incomplete streams retain their parsed events for the failure record', async () => {
  let failure;
  try { await read(chunks('data: {"choices":[]}\n\n')); } catch (error) { failure=error; }
  assert(failure);
  assert.equal(failure.stream_events.length,1);
  assert.deepEqual(failure.stream_events[0],{choices:[]});
});
