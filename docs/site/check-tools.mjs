import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const assets = ['sdk','tools','trials','search'].map(name =>
  readFileSync('target/site/assets/'+name+'.js','utf8')).join('\n');
const {sdkBytes, readFields, hex, headerPanel, treeLayout, signatureCost, median, trials, entries} = vm.runInNewContext(
  assets+'\n;({sdkBytes,readFields,hex,headerPanel,treeLayout,signatureCost,median,trials,entries})');
const {instance:{exports: sdk}} = await WebAssembly.instantiate(Buffer.from(sdkBytes,'base64'));
assert.equal(signatureCost(sdk,1), '3,373 B ÷ 1 reading = 3,373 B per reading');
assert.equal(signatureCost(sdk,256), '3,373 B ÷ 256 readings = 13.18 B per reading');
const payload = Buffer.from('temperature-celsius=21.5');
new Uint8Array(sdk.memory.buffer, sdk.input(), payload.length).set(payload);
const [ok,,header,key,sig,proof,commitment] = readFields(sdk,sdk.inspect(payload.length,0));
const cli = execFileSync('cargo',['run','--quiet','--locked','-p','vertices-sim'],{encoding:'utf8'});
assert.equal(ok[0], 1);
const fields = [...headerPanel(header,true).matchAll(/<code>([a-f0-9]+)<\/code>/g)];
assert.equal(fields.length,10);
assert.equal(fields.map(m=>m[1]).join(''),hex(header));
for (const [label,value] of Object.entries({
  ed25519_public_key:key,signature:sig,canonical_cbor:proof,content_hash:commitment
})) assert(cli.includes(label+': 0x'+hex(value)), label);
assert.equal(readFields(sdk,sdk.inspect(payload.length,1))[0][0],0);
assert.equal(sdk.inspect(0,0),0);
assert.equal(sdk.inspect(1025,0),0);
assert.equal(sdk.tree(0,0,0),0);
assert.equal(sdk.tree(257,0,0),0);
assert.equal(sdk.tree(5,5,0),0);
for (let n=1; n<=256; n++) {
  let digest;
  for (const i of new Set([0,Math.floor(n/2),n-1])) {
    const [valid,root,,path] = readFields(sdk,sdk.tree(n,i,0));
    assert.equal(valid[0],1);
    digest ??= hex(root);
    assert.equal(hex(root),digest);
    const {nodes} = treeLayout(n,i);
    assert.equal(nodes.filter(node=>node.sibling).length*48,path.length);
    assert.equal(nodes.filter(node=>node.active && node.size===1)[0].lo,i);
  }
  assert.equal(readFields(sdk,sdk.tree(n,0,1))[0][0],0);
}
assert.equal(trials.length,72);
for (const n of [1,5,64,256]) {
  const [a,b] = ['reduced','full'].map(mode=>trials.filter(t=>t[0]===mode && t[2]===n));
  assert.equal(a.length,9);
  assert.equal(b.length,9);
  a.forEach((row,i)=>assert.equal(row[1],b[i][1]));
  assert(median(a.map((t,i)=>t[4]/b[i][4]))>1);
}
assert(entries.some(e=>e[1]==='Wire format'));
console.log('WebAssembly matches vertices-sim. All 256 tree sizes, tampering and benchmark pairs passed.');
