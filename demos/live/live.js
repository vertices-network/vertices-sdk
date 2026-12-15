'use strict';
const $ = (id) => document.getElementById(id);
// Only decimal readings belong in the temperature column. Keep payload bytes
// out of HTML even if another sensor profile is connected in the future.
const temperature = (value) => Number(value).toFixed(2);
const clock = (seconds) => new Date(seconds * 1000).toLocaleTimeString('en-GB');
const short = (hex) => hex.slice(0, 10) + '…' + hex.slice(-8);
const svg = (width, height, body) => `<svg viewBox="0 0 ${width} ${height}">${body}</svg>`;
const text = (id, value) => {
  $(id).textContent = value;
};
const pressed = (id, on) => $(id).setAttribute('aria-pressed', String(on));
let state,
  follow = true,
  selection = 'signed',
  selected = null,
  lastKey = '',
  newest = 0;
let connected = false,
  drawing = 0;

function chart(rows) {
  const values = rows.slice(-40).map((r) => Number(r.payload));
  if (!values.length) return;
  const low = Math.min(...values),
    high = Math.max(...values);
  const mid = (low + high) / 2;
  const scale = 74 / Math.max(2, high - low);
  const points = values.map((v, i) => [292 - (values.length - 1 - i) * 7.3, 47 - (v - mid) * scale]);
  const path = 'M' + points.map((p) => p.join(',')).join(' L');
  $('chart').innerHTML = `<defs><linearGradient id="fill" x2="0" y2="1">
    <stop stop-color="white" stop-opacity=".35"/><stop offset="1" stop-color="white" stop-opacity="0"/>
    </linearGradient></defs>
    <path d="M0 17H300M0 47H300M0 77H300" stroke="#ffffff88" stroke-dasharray="3 5"/>
    <path fill="url(#fill)" d="${path} L292 94 L${points[0][0]} 94 Z"/>
    <path d="${path}" fill="none" stroke="white" stroke-width="2.3" stroke-linejoin="round"/>
    <circle cx="292" cy="${points.at(-1)[1]}" r="4" fill="white" stroke="var(--navy)" stroke-width="2"/>`;
}

async function parentHash(left, right) {
  const bytes = Uint8Array.from((left + right).match(/../g), (b) => parseInt(b, 16));
  const result = await crypto.subtle.digest('SHA-384', Uint8Array.of(1, ...bytes));
  return Array.from(new Uint8Array(result), (n) => n.toString(16).padStart(2, '0')).join('');
}

// Match the SDK's largest-power-of-two split, including short recovered batches.
async function tree(rows, selectedSeq) {
  const nodes = [],
    edges = [],
    siblings = [];
  async function visit(group, start, depth) {
    const leaf = group.length === 1;
    const active = group.some((r) => r.seq === selectedSeq);
    const x = (560 * (start + group.length / 2)) / rows.length;
    const y = leaf ? 162 : 22 + depth * 46;
    let hash = group[0].leaf;
    if (!leaf) {
      const split = 2 ** (Math.ceil(Math.log2(group.length)) - 1);
      const left = await visit(group.slice(0, split), start, depth + 1);
      const right = await visit(group.slice(split), start + split, depth + 1);
      hash = await parentHash(left.hash, right.hash);
      if (active) siblings.push(left.active ? right.hash : left.hash);
      for (const child of [left, right]) {
        const mid = (child.y + y) / 2;
        edges.push(`<path class="${child.active ? 'route' : ''}" fill="none" stroke="${child.active ? 'var(--sky)' : '#b6cad9'}"
          stroke-width="${child.active ? 2.4 : 1.5}" d="M${child.x} ${child.y}V${mid}H${x}V${y}"/>`);
      }
    }
    const label = leaf ? '#' + group[0].seq : hash.slice(0, 6);
    nodes.push(`<g ${leaf ? 'class="leaf" data-seq="' + group[0].seq + '"' : ''}>
      <title>${hash}</title><rect x="${x - 30}" y="${y - 14}" width="60" height="28" rx="3"
      fill="${active ? 'var(--navy)' : 'white'}" stroke="${active ? 'var(--navy)' : '#bfd1df'}"/>
      <text x="${x}" y="${y + 1}" fill="${active ? 'white' : 'var(--navy-hover)'}">${label}</text></g>`);
    return { hash, x, y, active };
  }
  const root = await visit(rows, 0, 0);
  return { hash: root.hash, siblings, image: svg(560, 185, edges.join('') + nodes.join('')) };
}

async function proof(batch, row) {
  const version = ++drawing;
  const result = await tree(batch.rows, row.seq);
  if (version !== drawing) return;
  const signed = Boolean(batch.root);
  const match =
    signed && result.hash === batch.root && JSON.stringify(result.siblings) === JSON.stringify(row.path);
  text(
    'range',
    `#${batch.first}–${batch.rows.at(-1).seq} · ${batch.rows.length} reading${batch.rows.length === 1 ? '' : 's'}`,
  );
  text('proofStatus', !signed ? 'Collecting' : match ? '✓ Verified' : 'Root mismatch');
  $('proofStatus').className = !signed ? '' : match ? 'good' : 'bad';
  $('tree').innerHTML = result.image;
  text(
    'explain',
    `Reading #${row.seq} · ${result.siblings.length} sibling hashes · ` +
      (signed
        ? `${row.proofBytes.toLocaleString()} B proof${batch.recovered ? ' · recovered' : ''}`
        : 'Provisional root until signed'),
  );
  const fields = [
    ['SHA-384 root', '48 B', result.hash],
    ['Ed25519', '64 B', batch.ed],
    ['ML-DSA-65', '3,309 B', batch.pq],
  ];
  $('hashes').innerHTML = fields
    .map(
      ([name, size, hash]) =>
        `<div class="detail"><b>${name}<small>${size}</small></b><code>${hash ? short(hash) : 'Awaiting seal'}</code></div>`,
    )
    .join('');
  const full = [
    ['Payload (°C)', row.payload],
    ['Metadata URI', row.uri],
    ['Payload hash', row.payloadHash],
    ['Leaf hash', row.leaf],
    ...result.siblings.map((h, i) => ['Sibling ' + (i + 1), h]),
    ...fields.map(([name, , hash]) => [name, hash]),
    ['Evidence digest', batch.digest],
  ];
  $('inspect').replaceChildren();
  for (const [label, value] of full) {
    if (!value) continue;
    const title = document.createElement('b'),
      block = document.createElement('pre');
    title.textContent = label;
    block.textContent = value;
    $('inspect').append(title, block);
  }
}

function render() {
  const s = state;
  const groups = s.batches.slice();
  const live = s.pending.length ? { first: s.pending[0].seq, rows: s.pending } : null;
  if (live) groups.push(live);
  const rows = groups.flatMap((g) => g.rows);
  const latest = rows.at(-1);
  text('device', s.device || 'Starting…');
  $('controls').hidden = Boolean(s.endpoint);
  $('peer').hidden = !s.endpoint;
  const c6Demo = s.fixture && latest?.uri === 'urn:vertices:demo:esp32-c6:synthetic-temperature';
  text(
    'source',
    c6Demo ? 'ESP32-C6 demo · Zenoh' : s.endpoint ? 'Zenoh · Direct TCP' : 'POSIX simulator',
  );
  text('peer', s.endpoint ? 'Read only · ' + s.endpoint : '');
  text(
    'profile',
    s.endpoint
      ? (c6Demo ? '· Simulated temperature' : '· Temperature') + (s.fixture ? ' · Public test keys' : '')
      : '· Simulated temperature · 1 Hz',
  );
  text(
    'uptime',
    s.endpoint
      ? `${s.uptime}s reported uptime`
      : `${s.uptime}s uptime · ${s.boots} boot${s.boots === 1 ? '' : 's'}`,
  );
  text(
    'footer',
    (s.endpoint
      ? 'Direct subscriber · Pinned enrollment · Provisional data is unauthenticated'
      : 'Local test node · Public test keys') +
      ' · Ed25519 and ML-DSA-65 signatures · Session data clears when the server stops.',
  );
  text('accepted', s.accepted.toLocaleString());
  text(
    'retries',
    `${s.retries} duplicate${s.retries === 1 ? '' : 's'} · ${s.gaps} gap${s.gaps === 1 ? '' : 's'}`,
  );
  text('progress', `Batch ${s.pending.length} / ${s.width}`);
  text('message', s.drop ? 'Next ACK will be dropped after verification' : s.message);
  $('slots').innerHTML = Array.from(
    { length: s.width },
    (_, i) => `<span class="${i < s.pending.length ? 'filled' : ''}"></span>`,
  ).join('');
  $('current').disabled = !live;
  $('sealed').disabled = !s.batches.length;
  if (!latest) return;
  text('temp', temperature(latest.payload));
  text('sampleTime', `#${latest.seq} · ${clock(latest.time)}`);
  chart(rows);
  let batch = groups.find((g) => g.rows.some((r) => r.seq === selected));
  if (!batch && selected !== null) selected = null;
  batch ||= (selection === 'live' ? live : s.batches.at(-1)) || groups.at(-1);
  const row = batch.rows.find((r) => r.seq === selected) || batch.rows.at(-1);
  pressed('current', batch === live);
  pressed('sealed', batch === s.batches.at(-1));
  const log = $('rows'),
    top = log.scrollTop,
    oldFirst = Number(log.firstElementChild?.dataset.seq);
  log.innerHTML = rows
    .map(
      (r) => `<button data-seq="${r.seq}"
    class="row${r.seq === row.seq ? ' selected' : ''}${r.seq > newest ? ' arrived' : ''}">
    <span>#${r.seq}</span><time>${clock(r.time)}</time><span>${temperature(r.payload)}</span>
    <span class="pill${r.path ? ' good' : ''}">${r.path ? 'Verified' : 'Pending'}</span></button>`,
    )
    .join('');
  newest = latest.seq;
  log.scrollTop = follow
    ? log.scrollHeight
    : Math.max(0, top - (rows[0].seq - (oldFirst || rows[0].seq)) * 44);
  const key = [batch.digest, row.seq, batch.rows.at(-1).leaf].join('/');
  if (key !== lastKey) {
    lastKey = key;
    proof(batch, row).catch((err) => {
      text('proofStatus', 'Proof unavailable');
      console.error(err);
    });
  }
}

function auto(on) {
  follow = on;
  pressed('follow', follow);
  text('follow', follow ? '↓ Auto-follow' : '↓ Resume');
}
$('follow').onclick = () => {
  auto(!follow);
  if (follow) {
    selected = null;
    render();
  }
};
$('rows').onscroll = () => {
  const log = $('rows');
  if (log.scrollHeight - log.clientHeight - log.scrollTop > 10) auto(false);
};
for (const id of ['tree', 'rows'])
  $(id).onclick = (event) => {
    const target = event.target.closest('[data-seq]');
    if (!target) return;
    selected = Number(target.dataset.seq);
    auto(false);
    render();
  };
for (const id of ['current', 'sealed'])
  $(id).onclick = () => {
    selection = id === 'current' ? 'live' : 'signed';
    selected = null;
    render();
  };

let active = false;
async function refresh() {
  if (active) return;
  active = true;
  try {
    const response = await fetch('/state', { signal: AbortSignal.timeout(2500) });
    if (!response.ok) throw Error(response.status);
    const next = await response.json();
    const changed =
      !connected ||
      !state ||
      state.revision !== next.revision ||
      state.endpoint !== next.endpoint ||
      state.accepted !== next.accepted ||
      state.pending.length !== next.pending.length ||
      state.message !== next.message ||
      state.boots !== next.boots ||
      state.drop !== next.drop;
    state = next;
    connected = true;
    text('age', state.age === null ? '—' : state.age.toFixed(1) + ' s');
    text(
      'status',
      state.online
        ? 'Online'
        : !state.endpoint && state.powered && state.age === null
          ? 'Starting'
          : 'Offline',
    );
    $('status').className = state.online ? 'good' : 'bad';
    text('powerLabel', state.powered ? 'Cut power' : 'Restore power');
    $('power').disabled = Boolean(state.endpoint);
    $('drop').disabled = Boolean(state.endpoint) || !state.powered;
    pressed('drop', state.drop);
    text('drop', state.drop ? 'Cancel ACK loss' : 'Drop next ACK');
    if (changed) render();
  } catch (error) {
    connected = false;
    text('status', 'Disconnected');
    $('status').className = 'bad';
    $('power').disabled = $('drop').disabled = true;
    text('message', 'Monitor unavailable · reconnecting');
  } finally {
    active = false;
  }
}
async function control(action) {
  if (!connected || state.endpoint) return;
  const response = await fetch('/' + action, { method: 'POST', headers: { 'X-Vertices-Demo': '1' } });
  if (!response.ok) return text('message', 'Control request failed');
  await refresh();
}
$('power').onclick = () => control(state.powered ? 'cut' : 'restore');
$('drop').onclick = () => control('drop');
refresh();
setInterval(refresh, 500);
