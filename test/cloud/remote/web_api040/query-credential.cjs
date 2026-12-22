// Installed-host query credentials use synthetic values only; no provider record changes.
const assert = require('node:assert/strict');
module.exports = async ({ cep, settings, approved, call, connection, sentinel, protect }) => {
  const secret = `${sentinel}+/=&?`;
  protect(secret);
  assert((await settings(JSON.stringify({ origin: 'https://httpbingo.org', methods: ['GET'],
    kind: 'api_key_query', parameter: 'subscription_key', secret }))).result);
  await approved({ url: 'https://httpbingo.org/status/200', connection });
  const duplicate = await call('http-request', 'http_request', {
    url: 'https://httpbingo.org/status/200?subscription_key=caller', connection,
  });
  assert.equal(duplicate.error?.code, -32010);
  assert.equal(duplicate.error?.message, 'Omit the saved credential parameter from request arguments');
  // Keep this failure path explicit; the original success helper still requires HTTP 200.
  const input = { url: 'https://httpbingo.org/anything', connection };
  const challenge = await call('http-request', 'http_request', input);
  assert.equal(challenge.error?.code, -32003);
  const id = challenge.error.data.approval_id;
  assert((await cep('approvals.approve', { approval_id: id })).result);
  const withheld = await call('http-request', 'http_request', input, id);
  assert.equal(withheld.result?.status, 'error');
  assert.equal(withheld.result?.code, 'private_response');
  assert.equal((await call('http-request', 'http_request', input, id)).error?.code, -32003);
};
