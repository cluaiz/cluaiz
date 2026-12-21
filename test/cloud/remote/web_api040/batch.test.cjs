const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {inspect} = require('./batch-preflight.cjs');

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(),'web040-batch-'));
  t.after(()=>fs.rmSync(root,{recursive:true,force:true}));
  const options = {engine:path.join(root,'engine'),tools:path.join(root,'tools'),model:path.join(root,'model'),
    browser:path.join(root,'browser'),owner:path.join(root,'owner'),modelId:'fixture-model',output:path.join(root,'results')};
  for (const dir of [options.engine,options.tools,options.model,options.owner,path.join(options.tools,'mcp/browser')]) fs.mkdirSync(dir,{recursive:true});
  fs.writeFileSync(path.join(options.engine,'Cargo.toml'),'fixture');
  for (const file of ['config.json','model_manifest.json','fixture.gguf']) fs.writeFileSync(path.join(options.model,file),'fixture');
  fs.writeFileSync(options.browser,'fixture binary, never executed');
  fs.writeFileSync(path.join(options.tools,'mcp/browser/package.json'),JSON.stringify({execution:{args:['-y','agent-browser@0.41.2','mcp']}}));
  return options;
}

test('batch preflight checks existing inputs and exact browser version without invoking a browser', t=>{
  const options = fixture(t);
  let versions = 0;
  assert.deepEqual(inspect(options,binary=>{assert.equal(binary,fs.realpathSync(options.browser));versions++;return 'agent-browser 0.41.2\n';}),
    {model_files:1,browser_version:'0.41.2'});
  assert.equal(versions,1);
  assert.throws(()=>inspect(options,()=> 'agent-browser 0.40.0'),/does not match/);
  assert.throws(()=>inspect({...options,modelId:''},()=>''),/model id/);
  fs.unlinkSync(path.join(options.model,'fixture.gguf'));
  assert.throws(()=>inspect(options,()=>''),/weights/);
});

test('batch preflight refuses owner model/output trees and existing results before builds', t=>{
  const options = fixture(t);
  const ownerHome = path.join(options.owner,'.cluaiz'); fs.mkdirSync(ownerHome);
  assert.throws(()=>inspect({...options,model:ownerHome},()=>''),/Owner home/);
  assert.throws(()=>inspect({...options,output:path.join(ownerHome,'results')},()=>''),/Owner output/);
  fs.mkdirSync(options.output);
  assert.throws(()=>inspect(options,()=>''),/reuse results/);
});

test('browser resource evidence counts only the fresh baseline interval', ()=>{
  const count = require('./browser-counts.cjs');
  const hits = [{path:'/image.svg'},{path:'/script.js'},{path:'/style.css'}];
  assert.equal(count(hits,1,3,'/image.svg'),0,'old requests do not establish a fresh baseline');
  hits.push({path:'/image.svg'});
  assert.equal(count(hits,3,4,'/image.svg'),1);
  assert.equal(count(hits,4,hits.length,'/image.svg'),0);
});

test('batch CLI refuses a laptop invocation before loading model or browser inputs',()=>{
  const result = require('node:child_process').spawnSync(process.execPath,[path.join(__dirname,'batch-preflight.cjs')],
    {env:{...process.env,CLUAIZ_ALLOW_HEAVY_TESTS:''},encoding:'utf8'});
  assert.equal(result.status,2);
  assert(result.stderr.includes('Preflight failed'));
  assert.equal(result.stdout,'');
  assert(!result.stderr.includes(os.homedir()));
});
