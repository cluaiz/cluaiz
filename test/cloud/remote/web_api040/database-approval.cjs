// Future installed Engine proof. Only dedicated local-to-VM synthetic databases.
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fixtureDsn = require('./db-fixture.cjs');
module.exports = async ({ cep, project, protect }) => {
  assert.equal(process.env.CLUAIZ_ALLOW_HEAVY_TESTS,'authorized-test-vm');
  assert.equal(process.env.QA040_DB_FIXTURE_ONLY,'fixture040');
  const cases = ['POSTGRES','MYSQL','MONGODB'].map(kind=>{
    const label = kind.toLowerCase();
    const read = fixtureDsn(process.env[`QA040_${kind}_DSN`],label);
    const write = fixtureDsn(process.env[`QA040_${kind}_WRITE_DSN`],label);
    for (const value of [read,write]) {
      protect(value); const url = new URL(value);
      protect(url.password); protect(decodeURIComponent(url.password));
    }
    return { label,read,write };
  });
  const settings = async (name,key,value) => {
    assert((await cep('tools.set_settings',{kind:'mcp',name,patch:{user_settings:{[key]:value}}})).result);
    assert((await cep('tools.set_settings',{kind:'mcp',name,patch:{enabled:true,permissions:{network:true}}})).result);
  };
  const call = (name,fn,input,approval) => cep('tools.call',{kind:'mcp',name,fn,input,
    ...(approval?{_meta:{approval}}:{})},`native-${name}-${fn}`);
  const challenge = async (name,fn,input) => {
    const reply = await call(name,fn,input);
    assert.equal(reply.error?.code,-32003);
    assert(reply.error.data.approval_id);
    return reply.error.data.approval_id;
  };
  const approve = async id=>assert.equal((await cep('approvals.approve',{approval_id:id})).result?.approval?.status,'approved');
  const unpack = result=>JSON.parse(result.content.find(item=>item.type==='text').text);
  for (const fixture of cases) {
    const mongo = fixture.label === 'mongodb';
    const reader = mongo?'mongodb':'sql-database';
    const writer = mongo?'mongodb-write':'sql-database-write';
    const readKey = mongo?'MDB_MCP_CONNECTION_STRING':'CLUAIZ_SQL_DSN';
    const writeKey = mongo?'MDB_MCP_CONNECTION_STRING':'CLUAIZ_SQL_WRITE_DSN';
    const label = 'fixture040-approved-'+crypto.randomUUID();
    await settings(reader,readKey,fixture.read);
    await settings(writer,writeKey,fixture.write);
    await settings(writer,'CLUAIZ_DATABASE_PROJECT',project);
    try {
      const fn = mongo?'insert-many':'execute_sql';
      const input = mongo?{connectionId:'preconfigured',database:'fixture040',collection:'fixture_items',documents:[{_id:label,label}]}
        : {sql:`UPDATE fixture_items SET label = '${label}' WHERE id = 1`};
      if (!mongo) {
        const before = unpack((await call(reader,'execute_sql',{sql:'SELECT id,label FROM fixture_items WHERE id=1'})).result);
        assert.equal(before.data.statements[0].rows.length,1,'Seed the dedicated fixture row');
        assert(before.data.statements[0].rows[0].label.startsWith('fixture040'));
      }
      const id = await challenge(writer,fn,input);
      await approve(id);
      const tampered = structuredClone(input);
      if (mongo) tampered.documents[0].label='unapproved'; else tampered.sql += ' AND id=2';
      assert.equal((await call(writer,fn,tampered,id)).error?.code,-32003,'Changed input must not use approval');
      const result = (await call(writer,fn,input,id)).result;
      assert(result,'Approved native write must return a result');
      if (mongo) assert.equal(result.structuredContent.insertedCount,1);
      else assert.equal(unpack(result).success,true);
      assert.equal((await call(writer,fn,input,id)).error?.code,-32003,'Approval replay must fail');
      const read = mongo?await call(reader,'find',{connectionId:'preconfigured',database:'fixture040',collection:'fixture_items',filter:{_id:label},limit:1})
        : await call(reader,'execute_sql',{sql:'SELECT id,label FROM fixture_items WHERE id=1'});
      const rows = mongo?read.result.structuredContent.documents:unpack(read.result).data.statements[0].rows;
      assert.equal(rows.length,1); assert.equal(rows[0].label,label);
      // Saved connection change must invalidate this still-unused exact approval.
      const stale = await challenge(writer,fn,input); await approve(stale);
      const changed = new URL(fixture.write); changed.password += '-changed';
      protect(changed.href); protect(changed.password); protect(decodeURIComponent(changed.password));
      await settings(writer,writeKey,changed.href);
      assert.equal((await call(writer,fn,input,stale)).error?.code,-32003);
      await settings(writer,writeKey,fixture.write);
      const flowLabel = label+'-workflow';
      const flowInput = mongo?{connectionId:'preconfigured',database:'fixture040',collection:'fixture_items',documents:[{_id:flowLabel,label:flowLabel}]}
        :{sql:`UPDATE fixture_items SET label = '${flowLabel}' WHERE id = 1`};
      const readRows = async () => {
        const read = mongo?await call(reader,'find',{connectionId:'preconfigured',database:'fixture040',collection:'fixture_items',filter:{_id:flowLabel},limit:1})
          :await call(reader,'execute_sql',{sql:'SELECT id,label FROM fixture_items WHERE id=1'});
        assert(read.result);
        return mongo?read.result.structuredContent.documents:unpack(read.result).data.statements[0].rows;
      };
      await require('./database-workflow.cjs')({cep,project,writer,fn,input:flowInput,label:fixture.label,readRows,mongo});
    } finally {
      await settings(writer,writeKey,'');
      await settings(writer,'CLUAIZ_DATABASE_PROJECT','');
      await settings(reader,readKey,'');
    }
  }
};
