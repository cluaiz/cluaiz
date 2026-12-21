// Read the Engine's actual SSE tool results, bounded independently of model output.
const assert = require('node:assert/strict');
async function read(body) {
  const decoder = new TextDecoder();
  let buffer = '', bytes = 0, content = '', done = false;
  const events = [], tools = [];
  function frame(text) {
    const data = text.split('\n').filter(line => line.startsWith('data:')).map(line => line.slice(5).trimStart()).join('\n');
    if (!data) return;
    if (data === '[DONE]') { done = true; return; }
    const event = JSON.parse(data);
    assert(!event.error, 'chat stream reported an error');
    events.push(event);
    for (const choice of event.choices || []) {
      content += choice.delta?.content || '';
      if (choice.delta?.tool_result) tools.push(choice.delta.tool_result);
    }
  }
  try {
  for await (const chunk of body) {
    bytes += chunk.byteLength;
    assert(bytes <= 1024 * 1024, 'chat stream exceeded fixture byte budget');
    buffer = (buffer + decoder.decode(chunk, {stream:true})).replace(/\r\n/g, '\n');
    let end;
    while ((end = buffer.indexOf('\n\n')) >= 0) {
      frame(buffer.slice(0, end)); buffer = buffer.slice(end + 2);
    }
  }
  buffer += decoder.decode();
  if (buffer.trim()) frame(buffer);
  assert(done, 'incomplete chat stream');
  } catch (error) {
    error.stream_events = events; error.stream_tail = buffer.slice(0, 4096);
    throw error;
  }
  return { choices:[{message:{content}}], tool_results:tools, events, completed:true };
}
function readPolicy(reply, fixture) {
  return reply.tool_results?.some(tool => {
    let output = tool.output_result;
    if (typeof output === 'string') { try { output = JSON.parse(output); } catch { return false; } }
    return tool.category === 'plugin' && tool.status === 'completed' && tool.input_payload?.url === fixture.url
      && output?.status === 'success' && output.url === fixture.url && output.truncated === false
      && typeof output.content === 'string' && output.content.includes(fixture.phrase);
  }) === true;
}
module.exports = {read, readPolicy};
