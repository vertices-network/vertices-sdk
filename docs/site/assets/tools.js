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

function treeView(count, selected, step = Infinity) {
  const { nodes, edges, slot } = treeLayout(count, selected);
  const levels = Math.max(...nodes.map(n => n.depth));
  const width = Math.max(480, slot * 82 + 10);
  const height = 80 + levels * 62;
  for (const n of nodes) {
    n.x = (n.x + .5) * width / slot;
    n.y = 40 + (n.size === 1 && count <= 8 ? levels : n.depth) * 62;
  }
  // The guided exercise reveals one parent and its sibling at a time.
  const frontier = nodes.find(n => n.active && n.size === 1).depth - step;
  const lines = edges.map(([a,b]) => {
    const mid = a.y + 31;
    const visible = a.depth >= frontier;
    return `<path class="${!visible ? '' : b.active ? 'path' : b.sibling ? 'sib' : ''}" d="M${a.x} ${a.y} V${mid} H${b.x} V${b.y}"/>`;
  }).join('');
  const boxes = nodes.map(n => {
    const root = n.depth === 0;
    const leaf = n.size === 1;
    const label = root ? (leaf ? 'Root · 1' : 'Merkle root') :
      leaf ? `R${n.lo+1}` : `H${n.lo+1}–${n.lo+n.size}`;
    const w = root ? 116 : leaf ? 60 : 78;
    const visible = n.depth >= frontier + Number(n.sibling);
    const state = !visible ? '' : n.active ? (leaf ? 'selected' : 'path') : n.sibling ? 'sib' : '';
    const action = leaf || (!n.active && count > 8)
      ? `tabindex="0" role="button" aria-label="Select reading ${n.lo+1}" aria-pressed="${n.active}" data-leaf="${n.lo}"` : '';
    return `<g class="${state}" transform="translate(${n.x} ${n.y})" ${action}>
      <rect x="${-w/2}" y="-17" width="${w}" height="34"/>
      <text y="5" text-anchor="middle">${label}</text></g>`;
  }).join('');
  return `<svg role="group" aria-label="Merkle tree with reading ${selected+1} selected" style="min-width:${Number.isFinite(step) ? 0 : Math.max(300,slot*64)}px" viewBox="0 0 ${width} ${height}">${lines}${boxes}</svg>`;
}

function signatureCost(wasm, count) {
  const total = wasm.hybrid_signature_bytes();
  const average = (total / count).toLocaleString('en-US', { maximumFractionDigits: 2 });
  return `${total.toLocaleString('en-US')} B ÷ ${count} ${count === 1 ? 'reading' : 'readings'} = ${average} B per reading`;
}

function streamSnapshot(wasm, count) {
  const [length, size, tally, root] = readFields(wasm, wasm.accumulate(count));
  const uint = bytes => bytes.reduceRight((n, b) => 256*n + b, 0);
  const n = uint(length);
  return {n, slots: streamSlots(n), reserved: uint(size), archived: uint(tally), root: hex(root)};
}

// Occupied slots correspond to the set bits of the leaf count.
function streamSlots(n) {
  const slots = [];
  let end = n;
  for (let capacity = 1; capacity <= 256; capacity *= 2) {
    const active = Boolean(n & capacity);
    const start = end - capacity + 1;
    const label = capacity === 1 ? 'R' + end : 'R' + start + '–' + end;
    slots.push({capacity, label: active ? label : null});
    if (active) end -= capacity;
  }
  return slots;
}

function showAccumulator(el, wasm) {
  el.innerHTML = `<div class="controls">
    <button class="next-step">Add reading</button>
    <button data-count="7">Jump to 7</button><button data-count="255">Jump to 255</button>
    <button class="reset" data-count="0">Reset</button></div>
    <div class="stream-slider"><label for="stream-count">Readings</label>
      <input type="range" id="stream-count" min="0" max="256" value="7">
      <output for="stream-count"></output></div>
    <div class="stream-board"><strong>Hash slots</strong> · grouped by number of readings
      <ol class="slots"></ol>
      <div class="merge" role="status"></div>
    </div>
    <div class="stream-budget">
      <div><span>Accumulator on device</span><strong></strong><div><i></i></div></div>
      <div><span>All encoded leaves</span><strong></strong><div><i></i></div></div>
    </div>
    <div class="metrics"><span class="active-hashes"></span><span class="root-prefix"></span></div>`;
  const input = el.querySelector('input');
  const next = el.querySelector('.next-step');
  const budgets = el.querySelectorAll('.stream-budget > div');
  let saved;
  function snapshot(n) {
    if (!saved && wasm) {
      try {
        return streamSnapshot(wasm, n);
      } catch (error) {
        console.warn('Using precomputed accumulator results.', error);
      }
    }
    if (!saved) {
      saved = JSON.parse(document.getElementById('stream-samples').textContent);
      const note = document.createElement('div');
      note.className = 'metrics';
      note.textContent = 'Showing examples precomputed with the Rust SDK.';
      el.append(note);
    }
    const [archived, root] = saved.samples[n];
    return {n, slots: streamSlots(n), reserved: saved.reserved, archived, root};
  }
  function draw(count) {
    const {n, slots, reserved, archived, root} = snapshot(count);
    const active = slots.filter(s => s.label);
    input.value = n;
    next.disabled = n === 256;
    el.querySelector('output').value = n + ' / 256';
    el.querySelector('.slots').innerHTML = slots.map(({capacity,label}) =>
      `<li class="${label ? 'occupied' : ''}"><span>${capacity}</span>
      <b>${label || '—'}</b></li>`).join('');
    const merges = n ? slots.indexOf(active[0]) : 0;
    el.querySelector('.merge').textContent = !n ? 'Empty batch. Add a reading to fill the first slot.'
      : !merges ? 'R' + n + ' occupies the first slot. No merge needed.'
      : 'Adding R' + n + ' triggered ' + merges + (merges === 1 ? ' merge' : ' merges') +
        ', leaving one hash for ' + active[0].label + '.';
    if (merges) {
      const path = Array.from({length: merges+1}, (_,i) => i ? 'R' + (n-2**i+1) + '–' + n : 'R' + n);
      const trace = document.createElement('div');
      trace.className = 'merge-trace';
      for (const label of path) {
        const step = document.createElement('span');
        step.textContent = label;
        trace.append(step);
      }
      el.querySelector('.merge').append(trace);
    }
    [reserved, archived].forEach((bytes,i) => {
      budgets[i].querySelector('strong').textContent = bytes.toLocaleString('en-US') + ' B';
      budgets[i].querySelector('i').style.width = (100 * bytes / Math.max(archived, reserved)) + '%';
    });
    el.querySelector('.active-hashes').textContent = active.length +
      (active.length === 1 ? ' active hash' : ' active hashes') + ' · ' + (active.length * 48) + ' B';
    el.querySelector('.root-prefix').innerHTML = root ? 'Root <code>' + root.slice(0,16) + '…</code>' : 'No root yet';
  }
  input.oninput = () => draw(input.valueAsNumber);
  next.onclick = () => draw(input.valueAsNumber + 1);
  el.querySelectorAll('[data-count]').forEach(button => {
    button.onclick = () => draw(Number(button.dataset.count));
  });
  draw(input.valueAsNumber);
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

function pqBytes(value) {
  return value.toLocaleString('en-US', {maximumFractionDigits: 2}) + ' B';
}

function compareBytes(labels, values) {
  const max = Math.max(...values);
  return values.map((bytes, i) => `<div>
    <span>${labels[i]}</span><strong>${pqBytes(bytes)}</strong>
    <div aria-hidden="true"><i style="width:${100 * bytes / max}%"></i></div></div>`).join('');
}

function batchCosts(count) {
  // Raw signature lengths from RFC 8032 and FIPS 204, Table 2.
  const ed = 64, pq = 3309;
  const separate = ed * count;
  const hybrid = ed + pq;
  return {separate, hybrid, perReading: hybrid / count, saved: separate - hybrid};
}

function showPqBatch(el) {
  el.innerHTML = `<div class="stream-slider"><label for="pq-count">Readings</label>
    <input id="pq-count" type="range" min="1" max="256" value="52">
    <output for="pq-count"></output></div>
    <div class="choices" role="group" aria-label="Batch size presets">
      ${[1,52,53,256].map(n => `<button data-count="${n}">${n}</button>`).join('')}
    </div>
    <div class="stream-budget"></div>
    <div class="metrics" role="status"></div>`;
  const input = el.querySelector('input');
  const buttons = el.querySelectorAll('button');
  function draw(n) {
    const {separate, hybrid, perReading, saved} = batchCosts(n);
    input.value = n;
    el.querySelector('output').value = n + ' / 256';
    buttons.forEach(b => b.setAttribute('aria-pressed', String(Number(b.dataset.count) === n)));
    el.querySelector('.stream-budget').innerHTML = compareBytes(
      ['Ed25519 per reading × ' + n, 'One hybrid pair'], [separate, hybrid]);
    el.querySelector('.metrics').innerHTML = `<strong>${pqBytes(perReading)} per reading</strong>
      <span>The hybrid pair uses ${pqBytes(Math.abs(saved))} ${saved > 0 ? 'less' : 'more'} in total.</span>`;
  }
  buttons.forEach(b => { b.onclick = () => draw(Number(b.dataset.count)); });
  input.oninput = () => draw(input.valueAsNumber);
  draw(input.valueAsNumber);
}

async function startTools() {
  const local = {'signature-rule': showSignatureRule, receiver: showReceiver, benchmarks: showBench,
    'pq-batch': showPqBatch};
  const sdk = {accumulator: showAccumulator, gateway: showGateway, tree: showTree, inspector: showInspector, 'hash-lab': showHashes, walk: showWalk};
  let instance;
  for (const el of document.querySelectorAll('.lab')) {
    try {
      if (local[el.id]) {
        local[el.id](el);
        continue;
      }
      if (!instance) {
        const bytes = Uint8Array.from(atob(sdkBytes), c => c.charCodeAt(0));
        instance = (await WebAssembly.instantiate(bytes)).instance;
      }
      sdk[el.id](el, instance.exports);
    } catch (error) {
      if (el.id === 'accumulator' && !instance) {
        console.warn('Using precomputed accumulator results.', error);
        showAccumulator(el, null);
        continue;
      }
      el.textContent = typeof WebAssembly === 'undefined' && sdk[el.id]
        ? 'This tool needs a browser with WebAssembly enabled.'
        : 'This tool could not start. Reload the page to fetch the latest version.';
      console.error(error);
    }
  }
}

function payloadDigest(wasm, text) {
  const bytes = new TextEncoder().encode(text);
  if (!bytes.length || bytes.length > 1024) return null;
  new Uint8Array(wasm.memory.buffer, wasm.input(), bytes.length).set(bytes);
  return readFields(wasm, wasm.payload_hash(bytes.length))[0];
}

// Keep the original verified device statement fixed as the gateway changes the payload.
function signedReading(wasm, original) {
  const bytes = new TextEncoder().encode(original);
  if (!bytes.length || bytes.length > 1024) throw new RangeError('Invalid reading length');
  new Uint8Array(wasm.memory.buffer, wasm.input(), bytes.length).set(bytes);
  const [verified, signed] = readFields(wasm, wasm.inspect(bytes.length, false));
  if (!verified[0]) throw new Error('Demo signature verification failed');
  return received => {
    const digest = payloadDigest(wasm, received);
    return {signed, digest, matches: !!digest && signed.every((v,i) => digest[i] === v)};
  };
}

function showGateway(el, wasm) {
  const original = '21.5';
  const check = signedReading(wasm, 'temperature-celsius=' + original);
  el.innerHTML = `<div class="delivery">
    <div><small>Probe</small><strong>${original} °C</strong><span>Signed once</span></div>
    <div><small>Gateway</small><strong id="forwarded"></strong><button class="next-step"></button></div>
    <div><small>Auditor</small><strong id="verdict"></strong><span>From archive</span></div>
    </div>
    <div class="metrics" role="status"></div>
    <div class="bytes"><details><summary>Compare SHA-384 fingerprints</summary>
      Signed by the probe<code></code>Computed from the archive<code></code>
    </details></div>`;
  const button = el.querySelector('button');
  const verdict = el.querySelector('#verdict');
  const [source, archive] = el.querySelectorAll('code');
  function forward(changed) {
    const value = changed ? '27.5' : original;
    const {signed, digest, matches} = check('temperature-celsius=' + value);
    el.querySelector('#forwarded').textContent = value + ' °C';
    button.textContent = changed ? 'Restore original' : 'Change reading';
    verdict.className = matches ? 'ok' : 'bad';
    verdict.textContent = matches ? '✓ Match' : '✕ Reject';
    el.querySelector('.metrics').textContent = matches
      ? 'The archived reading matches the one the probe signed.'
      : 'The auditor rejects ' + value + ' °C. The original signature still verifies, but the fingerprint of the received reading differs.';
    source.textContent = hex(signed);
    archive.textContent = hex(digest);
    button.onclick = () => forward(!changed);
  }
  forward(false);
}

function changedBits(original, received) {
  return Array.from(original, (b,i) => (b ^ received[i]).toString(2).padStart(8, '0')).join('');
}

function showHashes(el, wasm) {
  const original = payloadDigest(wasm, '21.5');
  el.innerHTML = `<div class="controls"><strong>Sent <code>21.5</code></strong>
    <label>Received <input value="21.4" maxlength="64" spellcheck="false"></label>
    <button class="reset">Match original</button></div>
    <div class="choices"><button>Flip one bit</button><button>Add a trailing zero</button></div>
    <div class="bit-grid" aria-hidden="true"></div>
    <div class="metrics" aria-live="polite"></div><div class="bytes"></div>`;
  const input = el.querySelector('input');
  const grid = el.querySelector('.bit-grid');
  function compare() {
    const received = payloadDigest(wasm, input.value);
    const bits = received ? changedBits(original, received) : '';
    const open = Array.from(el.querySelectorAll('.bytes details'), node => node.open);
    grid.innerHTML = Array.from(bits, bit => bit === '1' ? '<i class="changed"></i>' : '<i></i>').join('');
    el.querySelector('.metrics').textContent = received
      ? `${bits.split('1').length - 1} of 384 digest bits changed` : 'Enter a reading to compare.';
    el.querySelector('.bytes').innerHTML = received
      ? bytesPanel('Original SHA-384', original, open[0]) + bytesPanel('Received SHA-384', received, open[1]) : '';
  }
  input.oninput = compare;
  el.querySelectorAll('button').forEach((button, i) => {
    button.onclick = () => { input.value = ['21.5','21.4','21.50'][i]; compare(); };
  });
  compare();
}

// The layout visits children before parents. This gives the bottom-up order
// of the sibling bytes returned by vertices_core::merkle.
function proofSteps(count, selected) {
  function name(n) {
    return n.size === 1 ? 'H' + (n.lo + 1) : `H${n.lo + 1}–${n.lo + n.size}`;
  }
  let running = 'H' + (selected + 1);
  return treeLayout(count, selected).edges
    .filter(([,child]) => child.sibling)
    .map(([parent,node]) => {
      const side = node.lo < selected ? 'left' : 'right';
      const sibling = name(node);
      const [left, right] = side === 'left' ? [sibling, running] : [running, sibling];
      running = parent.depth ? name(parent) : 'Root';
      return {side, sibling, left, right, result: running};
    });
}

function showWalk(el, wasm) {
  el.innerHTML = `<div class="controls"><label>Reading
    <select>${[1,2,3,4,5].map(n => `<option>${n}</option>`).join('')}</select></label>
    <button class="reset">Back</button><button class="next-step">Next step →</button></div>
    <div class="plot"></div><div class="walk-info" aria-live="polite"></div>`;
  const select = el.querySelector('select'), plot = el.querySelector('.plot');
  const prev = el.querySelector('.reset'), next = el.querySelector('.next-step');
  let step = 0, steps;
  function draw() {
    const index = Number(select.value) - 1;
    steps = proofSteps(5, index);
    const [valid, root,, path] = readFields(wasm, wasm.tree(5, index, 0));
    if (!valid[0] || path.length !== steps.length * 48) throw new Error('Invalid example path');
    plot.innerHTML = treeView(5, index, step);
    prev.disabled = step === 0;
    next.textContent = step === steps.length ? 'Start over' : 'Next step →';
    const current = steps[step - 1];
    let detail = `The proof supplies ${steps.length} sibling ${steps.length === 1 ? 'hash' : 'hashes'} (${path.length} bytes). Start by hashing leaf ${index + 1}.`;
    let formula = `H${index + 1} = SHA-384(0x00 || leaf ${index + 1})`;
    if (current) {
      const prefix = hex(path.slice((step - 1) * 48, (step - 1) * 48 + 8));
      detail = `Place <strong>${current.sibling}</strong> (<code>${prefix}…</code>) on the ${current.side}. Hash these 97 bytes together.`;
      formula = `${current.result} = SHA-384(0x01 || ${current.left} || ${current.right})`;
    }
    const final = step === steps.length
      ? `<div class="ok">✓ SDK inclusion verified · Root <code>${hex(root.slice(0,8))}…</code></div>` : '';
    el.querySelector('.walk-info').innerHTML = `<strong>Step ${step} of ${steps.length}</strong><p>${detail}</p>
      <code class="walk-formula">${formula}</code>${final}`;
  }
  select.onchange = () => { step = 0; draw(); };
  prev.onclick = () => { step--; draw(); };
  next.onclick = () => { step = step === steps.length ? 0 : step + 1; draw(); };
  plot.onclick = plot.onkeydown = e => {
    if (e.type === 'keydown' && !['Enter',' '].includes(e.key)) return;
    const target = e.target.closest('[data-leaf]');
    if (!target) return;
    e.preventDefault();
    select.value = String(Number(target.dataset.leaf) + 1);
    select.onchange();
    if (e.type === 'keydown') plot.querySelector('[aria-pressed=true]').focus();
  };
  select.value = '3';
  draw();
}

function signatureDecision(enrolled, ed, pq) {
  if (!enrolled) return 'Reject · The keys or range are outside trusted enrollment.';
  if (!ed && !pq) return 'Reject · Both signatures failed.';
  if (!ed) return 'Reject · Ed25519 failed. ML-DSA-65 alone is insufficient.';
  if (!pq) return 'Reject · ML-DSA-65 failed. No fallback to Ed25519.';
  return 'Pass · Both signatures match the authorized header. Check inclusion and replay separately.';
}

function showSignatureRule(el) {
  const checks = ['Enrollment authorizes the keys and range', 'Ed25519 verifies', 'ML-DSA-65 verifies'];
  el.innerHTML = `<div class="controls">Suite 1 · Policy model<button class="reset">Reset</button></div>
    ${checks.map(label => `<label class="tamper"><input type="checkbox" checked>${label}</label>`).join('')}
    <div class="metrics" aria-live="polite"><strong></strong></div>`;
  const boxes = Array.from(el.querySelectorAll('input'));
  const result = el.querySelector('.metrics strong');
  function update() {
    const states = boxes.map(box => box.checked);
    result.textContent = signatureDecision(...states);
    result.className = states.every(Boolean) ? 'ok' : 'bad';
  }
  el.onchange = update;
  el.querySelector('button').onclick = () => { boxes.forEach(box => box.checked = true); update(); };
  update();
}

// One fixed authenticated header per five-reading range, one active epoch.
// This teaching model keeps only session state and never accepts external proofs.
function receiverModel() {
  const seen = new Set();
  let end = 0;
  return {
    seen,
    get end() { return end; },
    deliver(sequence) {
      const start = sequence - (sequence - 1) % 5;
      if (seen.has(sequence)) return `Reject ${sequence} · Already counted. The proof is still valid.`;
      if (start > end + 1) return `Reject ${sequence} · Gap. Expected a batch starting at ${end + 1}, received ${start}.`;
      const fresh = start > end;
      if (fresh) end = start + 4;
      seen.add(sequence);
      return fresh ? `Accept ${sequence} · Reserved range ${start}–${end}. Only this reading was added.`
        : `Accept ${sequence} · This reading was still unseen in range ${start}–${start + 4}.`;
    }
  };
}

function showReceiver(el) {
  let model;
  el.innerHTML = `<div class="controls">Ingestion model<button class="reset">Reset</button></div>
    <div class="choices">Deliver reading ${[3,5,6,11].map(n => `<button>${n}</button>`).join('')}</div>
    <div class="ranges"></div><div class="walk-info" aria-live="polite"></div>`;
  function draw(decision) {
    el.querySelector('.ranges').innerHTML = [1,6,11].map(start => {
      const cells = Array.from({length:5}, (_,i) => {
        const seq = start+i;
        return `<span class="${model.seen.has(seq) ? 'counted' : ''}">${seq}</span>`;
      });
      return `<div class="${start <= model.end ? 'reserved' : ''}">${start <= model.end ? 'Reserved' : 'Unseen'}<div>${cells.join('')}</div></div>`;
    }).join('');
    const counted = Array.from(model.seen).sort((a,b) => a-b).join(', ') || 'none';
    el.querySelector('.walk-info').innerHTML = `<strong>${decision}</strong><div>Counted readings · ${counted}</div>`;
  }
  const reset = () => { model = receiverModel(); draw('Waiting for a batch starting at 1.'); };
  el.querySelector('.reset').onclick = reset;
  el.querySelectorAll('.choices button').forEach(button => {
    button.onclick = () => draw(model.deliver(Number(button.textContent)));
  });
  reset();
}

if (typeof document !== 'undefined') startTools();
else if (typeof module !== 'undefined') module.exports = {streamSnapshot};
