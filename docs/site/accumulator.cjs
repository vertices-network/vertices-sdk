// Save exactly the values shown by the lesson for browsers without WebAssembly.
const { readFileSync } = require('node:fs');
const { streamSnapshot } = require('./assets/tools.js');

const wasm = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(process.argv[2]))).exports;
const { reserved } = streamSnapshot(wasm, 0);
const samples = Array.from({length: 257}, (_, count) => {
  const { archived, root } = streamSnapshot(wasm, count);
  return [archived, root.slice(0, 16)];
});
process.stdout.write(JSON.stringify({reserved, samples}));
