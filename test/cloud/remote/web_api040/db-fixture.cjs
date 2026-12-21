// Keep synthetic database acceptance away from owner and external databases.
function fixtureDsn(raw, kind) {
  let url;
  try { url = new URL(raw); } catch { throw new Error('Invalid fixture database setting'); }
  const schemes = { postgres: ['postgres:', 'postgresql:'], mysql: ['mysql:'], mongodb: ['mongodb:'] };
  if (!schemes[kind]?.includes(url.protocol)
    || !['localhost', '127.0.0.1', '[::1]'].includes(url.hostname)
    || url.pathname !== '/fixture040' || url.search || url.hash) {
    throw new Error('Use the dedicated local fixture database without URL options');
  }
  let user;
  try {
    user = decodeURIComponent(url.username);
    decodeURIComponent(url.password);
  } catch { throw new Error('Invalid fixture account'); }
  if (!/^fixture040[a-z0-9_-]*$/i.test(user)) throw new Error('Use a dedicated fixture040 account');
  // Avoid discovery of other MongoDB replica-set hosts.
  url.search = ''; url.hash = '';
  if (kind === 'mongodb') url.search = '?directConnection=true';
  return url.href;
}
module.exports = fixtureDsn;
if (require.main === module) {
  try {
    for (const kind of ['POSTGRES','MYSQL','MONGODB']) {
      for (const suffix of ['DSN','WRITE_DSN']) fixtureDsn(process.env[`QA040_${kind}_${suffix}`],kind.toLowerCase());
    }
    process.stdout.write('Synthetic database fixture settings passed; values withheld.\n');
  } catch {
    process.stderr.write('All six dedicated local fixture database settings are required before builds.\n');
    process.exitCode = 2;
  }
}
