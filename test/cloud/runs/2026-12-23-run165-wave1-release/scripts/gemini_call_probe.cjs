// Where Gemini's thought_signature is lost: is it in the tool_calls that /v1/chat/completions answers with (stream false, as the
// automation agent step asks), and does the same call work when it is sent back? Prints flags only.
const fs = require('node:fs'), token = fs.readFileSync(process.env.CLUAIZ_HOME + '/session.token', 'utf8').trim();
const model = 'gemini/gemini-3.5-flash', tools = [{ type: 'function', function: { name: 'get_code', description: 'Returns the code of a box', parameters: { type: 'object', properties: { box: { type: 'string' } }, required: ['box'] } } }];
const ask = async extra => { const r = await fetch('http://127.0.0.1:8011/v1/chat/completions', { method: 'POST', headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
  body: JSON.stringify({ model, stream: false, temporary_chat: 'lite', max_tokens: 1000, tools, ...extra }), signal: AbortSignal.timeout(90000) }); return { status: r.status, body: await r.json() }; };
(async () => {
  const user = { role: 'user', content: 'Call get_code for box A, then tell me the code.' };
  const one = await ask({ messages: [user] }), message = one.body.choices?.[0]?.message, calls = message?.tool_calls ?? [];
  console.log('first', one.status, 'calls', calls.length, 'call keys', JSON.stringify(calls.map(c => Object.keys(c))), 'has thought_signature', JSON.stringify(one.body).includes('thought_signature'), one.body.error?.message ?? '');
  if (!calls.length) return;
  const two = await ask({ messages: [user, { role: 'assistant', content: message.content ?? '', tool_calls: calls }, ...calls.map(c => ({ role: 'tool', tool_call_id: c.id, content: 'code 7319' }))] });
  console.log('second', two.status, two.body.error?.message ?? two.body.choices?.[0]?.message?.content);
})().catch(e => console.log('probe error', e.message));
