import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { createHash } from 'node:crypto';

const assets = ['sdk','tools','trials','search'].map(name =>
  readFileSync('target/site/assets/'+name+'.js','utf8')).join('\n');
const {sdkBytes, readFields, hex, headerPanel, treeLayout, signatureCost, median, trials, entries,
       batchCosts, streamSnapshot, signedReading, payloadDigest, changedBits, proofSteps, signatureDecision, receiverModel} = vm.runInNewContext(
  assets+'\n;({sdkBytes,readFields,hex,headerPanel,treeLayout,signatureCost,median,trials,entries,batchCosts,streamSnapshot,signedReading,payloadDigest,changedBits,proofSteps,signatureDecision,receiverModel})', {TextEncoder});
const {instance:{exports: sdk}} = await WebAssembly.instantiate(Buffer.from(sdkBytes,'base64'));
assert.equal(signatureCost(sdk,1), '3,373 B ÷ 1 reading = 3,373 B per reading');
assert.equal(signatureCost(sdk,256), '3,373 B ÷ 256 readings = 13.18 B per reading');
for (let n=1; n<=256; n++) {
  const {separate, hybrid, perReading, saved} = batchCosts(n);
  assert.equal(hybrid,sdk.hybrid_signature_bytes());
  assert.equal(separate,64*n);
  assert.equal(perReading,3373/n);
  assert.equal(saved > 0,n >= 53);
}
assert.equal(batchCosts(52).saved,-45);
assert.equal(batchCosts(53).saved,19);
console.log('Post-quantum signature costs passed for all 256 batch sizes.');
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
assert.equal(sdk.accumulate(257),0);
const lesson = readFileSync('target/site/accumulator/index.html','utf8');
const saved = JSON.parse(lesson.match(/id="stream-samples">([^<]+)<\/script>/)[1]);
assert.equal(saved.samples.length,257);
assert.equal(saved.reserved,434);
assert.deepEqual(saved.samples[0],[0,'']);
const empty = streamSnapshot(sdk,0);
assert.equal(empty.root,'');
assert.equal(empty.archived,0);
assert.equal(empty.reserved,434);
let archiveBytes = 0;
for (let n=1; n<=256; n++) {
  const snapshot = streamSnapshot(sdk,n);
  assert.equal(snapshot.n,n);
  assert.equal(snapshot.reserved,434);
  const occupied = snapshot.slots.filter(s => s.label);
  assert.equal(occupied.reduce((sum,s) => sum + s.capacity,0),n);
  assert.equal(occupied.length,n.toString(2).split('1').length-1);
  let digest;
  for (const i of new Set([0,Math.floor(n/2),n-1])) {
    const [valid,root,leaf,path] = readFields(sdk,sdk.tree(n,i,0));
    if (i === n-1) archiveBytes += leaf.length;
    assert.equal(snapshot.root,hex(root));
    assert.equal(valid[0],1);
    digest ??= hex(root);
    assert.equal(hex(root),digest);
    const {nodes} = treeLayout(n,i);
    assert.equal(nodes.filter(node=>node.sibling).length*48,path.length);
    assert.equal(nodes.filter(node=>node.active && node.size===1)[0].lo,i);
  }
  assert.equal(snapshot.archived,archiveBytes);
  assert.deepEqual(saved.samples[n],[archiveBytes,digest.slice(0,16)]);
  assert.equal(readFields(sdk,sdk.tree(n,0,1))[0][0],0);
}
const labels = n => streamSnapshot(sdk,n).slots.filter(s=>s.label).map(s=>s.label).join(',');
assert.equal(labels(7),'R7,R5–6,R1–4');
assert.equal(labels(8),'R1–8');
assert.equal(labels(256),'R1–256');
assert.equal(labels(0),'');
assert.equal(streamSnapshot(sdk,7).root,hex(readFields(sdk,sdk.tree(7,0,0))[1]));
console.log('Streaming roots, occupied slots and encoded byte totals matched all 256 batch sizes.');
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

const sha384 = (...parts) => createHash('sha384').update(Buffer.concat(parts)).digest();
const audit = signedReading(sdk, payload.toString());
const sourceHash = hex(sha384(payload));
for (const value of ['21.5','27.5','21.50','21.5']) {
  const reading = 'temperature-celsius=' + value;
  const {signed, digest, matches} = audit(reading);
  assert.equal(hex(signed), sourceHash);
  assert.equal(hex(digest), hex(sha384(Buffer.from(reading))));
  assert.equal(matches, value === '21.5');
  // Both Overview tools reuse the same WebAssembly memory.
  assert.equal(readFields(sdk,sdk.tree(5,2,0))[0][0],1);
}
assert.equal(sdk.payload_hash(1025),0);
assert.equal(audit('').matches,false);
console.log('Gateway edits and restoration checked against the original signed reading.');

const baseline = payloadDigest(sdk, '21.5');
for (const [text, changes] of [['21.5',0], ['21.4',192], ['21.50',194]]) {
  const digest = payloadDigest(sdk, text);
  assert.equal(hex(digest), hex(sha384(Buffer.from(text))));
  assert.equal(changedBits(baseline, digest).replaceAll('0','').length, changes);
}
// Independently reconstruct every illustrated path in the five-leaf example.
for (let i=0; i<5; i++) {
  const [,root,leaf,path] = readFields(sdk,sdk.tree(5,i,0));
  const steps = proofSteps(5,i);
  assert.equal(steps.length, i === 4 ? 1 : 3);
  let hash = sha384(Buffer.of(0), leaf);
  steps.forEach(({side},k) => {
    const sibling = path.slice(48*k,48*(k+1));
    hash = side === 'left' ? sha384(Buffer.of(1), sibling, hash) : sha384(Buffer.of(1), hash, sibling);
  });
  assert.equal(hex(hash), hex(root));
}
assert.deepEqual(Array.from(proofSteps(5,2), s=>s.sibling), ['H4','H1–2','H5']);
assert.deepEqual(Array.from(proofSteps(5,2), s=>[s.left,s.right,s.result]), [
  ['H3','H4','H3–4'], ['H1–2','H3–4','H1–4'], ['H1–4','H5','Root']
]);
assert.equal(proofSteps(5,0)[0].left, 'H1');
assert.equal(proofSteps(5,1)[0].right, 'H2');
for (let mask=0; mask<8; mask++) {
  assert.equal(signatureDecision(mask&1, mask&2, mask&4).startsWith('Pass'), mask === 7);
}
const ledger = receiverModel();
for (const [reading,decision,end] of [[3,'Accept',5],[3,'Reject',5],[11,'Reject',5],[6,'Accept',10],[5,'Accept',10],[11,'Accept',15]]) {
  assert(ledger.deliver(reading).startsWith(decision));
  assert.equal(ledger.end,end);
}
assert.deepEqual([...ledger.seen],[3,6,5,11]);
console.log('Hash examples, proof order, hybrid policy and replay lesson passed.');
