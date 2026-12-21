// Fail before builds if the existing model/browser inputs are absent or belong to the owner.
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const within = (child,parent) => child === parent || child.startsWith(parent+path.sep);
function inspect({engine,tools,model,browser,modelId,output,owner=os.homedir()}, versionOf) {
  assert(modelId && !/[\r\n]/.test(modelId),'Exact test model id required');
  const roots = [engine,tools,model,browser].map(value=>{
    assert(value,'Existing Engine, Tools, model and browser paths are required');
    return fs.realpathSync(value);
  });
  const [engineRoot,toolsRoot,modelRoot,binary] = roots;
  const home = fs.realpathSync(owner);
  let forbidden = path.join(home,'.cluaiz');
  if (fs.existsSync(forbidden)) forbidden = fs.realpathSync(forbidden);
  for (const root of roots) assert(!within(root,forbidden),'Owner home is forbidden');
  if (output) {
    assert(!fs.existsSync(output),'Refusing to reuse results');
    const parent = fs.realpathSync(path.dirname(path.resolve(output)));
    assert(!within(parent,forbidden),'Owner output home is forbidden');
  }
  assert(fs.statSync(path.join(engineRoot,'Cargo.toml')).isFile(),'Engine source missing');
  for (const file of ['config.json','model_manifest.json']) {
    assert(fs.lstatSync(path.join(modelRoot,file)).isFile(),'Model metadata must be regular files');
  }
  const weights = fs.readdirSync(modelRoot).filter(file=>file.endsWith('.gguf')
    && fs.lstatSync(path.join(modelRoot,file)).isFile());
  assert(weights.length,'Existing test model weights required');
  assert(fs.statSync(binary).isFile(),'Existing browser binary required');
  const manifest = JSON.parse(fs.readFileSync(path.join(toolsRoot,'mcp/browser/package.json'),'utf8'));
  const pinned = manifest.execution.args.find(arg=>/^agent-browser@\d/.test(arg));
  assert(pinned,'Pinned browser version required');
  const version = pinned.slice('agent-browser@'.length);
  const versionOutput = versionOf ? versionOf(binary) : execFileSync(binary,['--version'],{encoding:'utf8',timeout:10000,windowsHide:true});
  assert(String(versionOutput).split(/[^0-9.]+/).includes(version),'Browser binary does not match the manifest');
  return {model_files:weights.length,browser_version:version};
}
module.exports = {inspect,within};
if (require.main === module) {
  try {
    assert.equal(process.env.CLUAIZ_ALLOW_HEAVY_TESTS,'authorized-test-vm');
    assert.equal(process.platform,'linux');
    const [engine,tools,output] = process.argv.slice(2);
    process.stdout.write(JSON.stringify(inspect({engine,tools,model:process.env.QA040_MODEL_DIR,
      modelId:process.env.QA040_MODEL,browser:process.env.QA040_BROWSER_BIN,output}))+'\n');
  } catch (error) {
    const reason = error.code==='ERR_ASSERTION' ? error.message : 'Required input could not be read';
    process.stderr.write(`Preflight failed: ${reason}. Supply existing isolated model files and the manifest-pinned browser binary before builds.\n`);
    process.exitCode=2;
  }
}
