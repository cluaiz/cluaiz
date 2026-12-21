// Scrub synthetic registered values, including nested JSON text in MCP replies.
module.exports = function mask(text, values) {
  const variants = new Set();
  for (const value of values) {
    if (!value) continue;
    let form = value;
    for (let depth = 0; depth < 4; depth++) {
      variants.add(form);
      form = JSON.stringify(form).slice(1,-1);
    }
  }
  for (const form of [...variants].sort((a,b)=>b.length-a.length)) text = text.split(form).join('<secret>');
  return text;
};
