// The playground example returns a sequence of u16-length-prefixed byte strings.
function readFields(wasm, length) {
  if (!length) throw new Error('Invalid input length or index');
  const bytes = new DataView(wasm.memory.buffer, wasm.output(), length);
  const fields = [];
  for (let pos = 0; pos < length;) {
    const size = bytes.getUint16(pos, true);
    pos += 2;
    fields.push(new Uint8Array(bytes.buffer, bytes.byteOffset + pos, size).slice());
    pos += size;
  }
  return fields;
}

function hex(bytes) {
  return Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
}

function bytesPanel(label, bytes, open = false) {
  return `<details ${open ? 'open' : ''}><summary>${label}<small>${bytes.length} B</small></summary><code>${hex(bytes)}</code></details>`;
}

// Partition as in vertices_core::merkle. Large trees show the proof frontier.
function treeLayout(count, selected) {
  const nodes = [], edges = [];
  let slot = 0;
  function visit(lo, size, depth, sibling = false) {
    const active = selected >= lo && selected < lo + size;
    const node = { lo, size, depth, active, sibling };
    if (size === 1 || (!active && count > 8)) {
      node.x = slot++;
    } else {
      const split = 2 ** (Math.ceil(Math.log2(size)) - 1);
      const left = visit(lo, split, depth + 1, active && selected >= lo + split);
      const right = visit(lo + split, size - split, depth + 1, active && selected < lo + split);
      node.x = (left.x + right.x) / 2;
      edges.push([node, left], [node, right]);
    }
    nodes.push(node);
    return node;
  }
  visit(0, count, 0);
  return { nodes, edges, slot };
}

function treeView(count, selected) {
  const { nodes, edges, slot } = treeLayout(count, selected);
  const levels = Math.max(...nodes.map(n => n.depth));
  const width = Math.max(480, slot * 82 + 10);
  const height = 80 + levels * 62;
  for (const n of nodes) {
    n.x = (n.x + .5) * width / slot;
    n.y = 40 + (n.size === 1 && count <= 8 ? levels : n.depth) * 62;
  }
  const lines = edges.map(([a,b]) => {
    const mid = a.y + 31;
    return `<path class="${b.active ? 'path' : b.sibling ? 'sib' : ''}" d="M${a.x} ${a.y} V${mid} H${b.x} V${b.y}"/>`;
  }).join('');
  const boxes = nodes.map(n => {
    const root = n.depth === 0;
    const leaf = n.size === 1;
    const label = root ? (leaf ? 'Root · 1' : 'Merkle root') :
      leaf ? `R${n.lo+1}` : `H${n.lo+1}–${n.lo+n.size}`;
    const w = root ? 116 : leaf ? 60 : 78;
    const state = n.active ? (leaf ? 'selected' : 'path') : n.sibling ? 'sib' : '';
    const action = leaf || (!n.active && count > 8)
      ? `tabindex="0" role="button" aria-label="Select reading ${n.lo+1}" aria-pressed="${n.active}" data-leaf="${n.lo}"` : '';
    return `<g class="${state}" transform="translate(${n.x} ${n.y})" ${action}>
      <rect x="${-w/2}" y="-17" width="${w}" height="34"/>
      <text y="5" text-anchor="middle">${label}</text></g>`;
  }).join('');
  return `<svg role="group" aria-label="Merkle tree with reading ${selected+1} selected" style="min-width:${Math.max(300,slot*64)}px" viewBox="0 0 ${width} ${height}">${lines}${boxes}</svg>`;
}

function signatureCost(wasm, count) {
  const total = wasm.hybrid_signature_bytes();
  const average = (total / count).toLocaleString('en-US', { maximumFractionDigits: 2 });
  return `${total.toLocaleString('en-US')} B ÷ ${count} ${count === 1 ? 'reading' : 'readings'} = ${average} B per reading`;
}

function showTree(el, wasm) {
  const full = location.pathname.includes('/merkle/');
  el.innerHTML = `<div class="controls">
    <label>Batch size <input id="count" type="number" min="1" max="256" value="5"></label>
    <label>Reading <select id="reading"></select></label>
    <button class="reset">Reset</button></div>
    <div class="signature-cost"><strong>Hybrid signatures stored once</strong>
      <output for="count"></output></div>
    <div class="plot"></div>
    <div class="legend"><span>Selected reading</span><span>Sibling hash</span><span>Proof path</span></div>
    <div class="metrics" aria-live="polite"></div>
    ${full ? '<label class="tamper"><input type="checkbox"> Change one leaf byte</label><div class="bytes"></div>' :
    '<a class="explore" href="./merkle/index.html">Inspect proof bytes →</a>'}`;
  const count = el.querySelector('#count'), reading = el.querySelector('#reading');
  const tamper = el.querySelector('[type=checkbox]');
  const plot = el.querySelector('.plot');
  function draw(idx) {
    const n = count.valueAsNumber;
    if (!count.checkValidity() || !Number.isInteger(n)) return;
    if (reading.options.length !== n) {
      reading.innerHTML = Array.from({length:n}, (_,i) => `<option value="${i}">${i+1}</option>`).join('');
    }
    const selected = Math.min(n-1, idx);
    reading.value = String(selected);
    el.querySelector('output').value = signatureCost(wasm, n);
    plot.innerHTML = treeView(n, selected);
    const [valid, root, leaf, proof] = readFields(wasm, wasm.tree(n,selected,!!tamper?.checked));
    const k = proof.length / 48;
    el.querySelector('.metrics').innerHTML = `<strong class="${valid[0] ? 'ok' : 'bad'}">${valid[0] ? '✓ Inclusion verified' : '✕ Root mismatch'}</strong>
      <span>${k} sibling${k === 1 ? '' : 's'} · ${proof.length} B</span>`;
    if (full) {
      let fields = bytesPanel('Root · SHA-384',root,true) + bytesPanel('Disclosed leaf',leaf);
      for (let i=0; i<k; i++) fields += bytesPanel('Sibling '+(i+1), proof.slice(i*48,(i+1)*48));
      el.querySelector('.bytes').innerHTML = fields;
    } else el.querySelector('.explore').href = `./merkle/index.html?count=${n}&reading=${selected+1}`;
  }
  count.required = true;
  count.oninput = reading.onchange = () => draw(Number(reading.value));
  if (tamper) tamper.onchange = count.oninput;
  el.querySelector('.reset').onclick = () => { count.value = 5; if (tamper) tamper.checked = false; draw(2); };
  plot.onclick = plot.onkeydown = e => {
    if (e.type === 'keydown' && !['Enter',' '].includes(e.key)) return;
    const target = e.target.closest('[data-leaf]');
    if (!target) return;
    e.preventDefault();
    draw(Number(target.dataset.leaf));
    if (e.type === 'keydown') plot.querySelector('[aria-pressed=true]').focus();
  };
  const query = new URLSearchParams(location.search);
  const size = Number(query.get('count')), num = Number(query.get('reading'));
  if (Number.isInteger(size) && size >= 1 && size <= 256) count.value = size;
  draw(Number.isInteger(num) && num >= 1 ? num-1 : 2);
}

// Decode only the SDK's generated singleton header. The wire decoder stays in Rust.
function headerPanel(bytes, open) {
  const names = ['Domain', 'Version', 'Suite', 'Device ID', 'Epoch', 'Key set ID',
    'First sequence', 'Reading count', 'Root'];
  if (bytes[0] !== 0x89) throw new Error('Expected the nine-field batch header');
  let offset = 1;
  const rows = names.map(name => {
    const start = offset;
    const prefix = bytes[offset++];
    const major = prefix >> 5;
    let length = prefix & 31;
    if (length === 24) length = bytes[offset++];
    else if (length > 24) throw new Error('Unexpected width in demo header');
    if (major === 2) offset += length;
    else if (major !== 0) throw new Error('Unexpected demo field');
    const encoded = hex(bytes.slice(start, offset));
    return `<div><span>${name}</span><code>${encoded}</code></div>`;
  });
  if (offset !== bytes.length) throw new Error('Unexpected demo header length');
  return `<details ${open ? 'open' : ''}><summary>Verification header · CBOR<small>${bytes.length} B</small></summary>
    <div class="hexmap"><div><span>Array of 9</span><code>89</code></div>${rows.join('')}</div></details>`;
}

function showInspector(el, wasm) {
  const initial = 'temperature-celsius=21.5';
  el.innerHTML = `<div class="controls"><label for="payload">Payload · UTF-8</label><button class="reset">Reset</button></div>
    <textarea id="payload" rows="2" maxlength="1024" spellcheck="false">${initial}</textarea>
    <label class="tamper"><input type="checkbox"> Flip one bit in the verification header</label>
    <div aria-live="polite" class="metrics"></div><div class="bytes"></div>`;
  const text = el.querySelector('textarea'), flip = el.querySelector('input');
  const metrics = el.querySelector('.metrics'), fields = el.querySelector('.bytes');
  function update() {
    const bytes = new TextEncoder().encode(text.value);
    if (!bytes.length || bytes.length > 1024) {
      metrics.textContent = 'Enter 1–1024 UTF-8 bytes.';
      fields.innerHTML = '';
      return;
    }
    new Uint8Array(wasm.memory.buffer, wasm.input(), bytes.length).set(bytes);
    const [ok,...data] = readFields(wasm, wasm.inspect(bytes.length,flip.checked));
    metrics.innerHTML = `<strong class="${ok[0] ? 'ok' : 'bad'}">${ok[0] ? '✓ Valid signature' : '✕ Invalid signature'}</strong><span>${bytes.length} input bytes</span>`;
    const labels = ['Payload · SHA-384','Verification header · CBOR','Ed25519 public key','Signature','Original proof · CBOR','Commitment · SHA-256'];
    const open = Array.from(fields.children, d => d.open);
    fields.innerHTML = labels.map((name,i) => i === 1 ? headerPanel(data[i],open[i] ?? true) : bytesPanel(name,data[i],open[i] ?? i===0)).join('');
  }
  text.oninput = flip.onchange = update;
  el.querySelector('.reset').onclick = () => { text.value=initial; flip.checked=false; update(); };
  update();
}

function median(values) {
  const v = [...values].sort((a,b) => a-b);
  return (v[Math.floor(v.length/2)] + v[Math.floor((v.length-1)/2)])/2;
}

function showBench(el) {
  el.innerHTML = `<div class="controls"><label>Readings per batch <select>${[1,5,64,256].map(n => '<option>'+n+'</option>').join('')}</select></label></div><div class="bars" aria-live="polite"></div>`;
  const select = el.querySelector('select');
  select.onchange = () => {
    const groups = ['reduced','full'].map(mode => trials.filter(t => t[0]===mode && t[2]===+select.value));
    const speed = median(groups[0].map((t,i) => t[4]/groups[1][i][4]));
    const lines = ['Build','Sign','Verify','Total','Peak stack'].map((title,i) => {
      const values = groups.map(g => i===4 ? stackBytes - Math.min(...trials.filter(t => t[0]===g[0][0]).map(t => t[7])) :
        median(g.map(t => i===3 ? t[3]+t[4]+t[5] : t[i+3]))/1000);
      return `<strong>${title}</strong>` + values.map((v,j) =>
        `<div class="bar"><span>${j?'Full':'Reduced'}</span><div><i style="width:${100*v/Math.max(...values)}%"></i></div><code>${i===4 ? v+' B' : v.toFixed(3)+' ms'}</code></div>`).join('');
    }).join('');
    el.querySelector('.bars').innerHTML = `<b>${speed.toFixed(3)}× median signing speedup with full RAM</b>${lines}`;
  };
  select.value='64';
  select.onchange();
}

async function startTools() {
  const el = document.querySelector('.lab');
  try {
    if (el.id === 'benchmarks') return showBench(el);
    const { instance } = await WebAssembly.instantiate(Uint8Array.from(atob(sdkBytes), c => c.charCodeAt(0)));
    if (el.id === 'tree') showTree(el,instance.exports);
    else showInspector(el,instance.exports);
  } catch (error) {
    el.textContent = 'Could not load this tool. Check that WebAssembly is enabled and reload.';
    console.error(error);
  }
}
if (typeof document !== 'undefined') startTools();
