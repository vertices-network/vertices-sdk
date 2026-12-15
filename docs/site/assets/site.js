const $ = selector => document.querySelector(selector);
const base = document.body.dataset.base;
const finder = $('#finder'), query = $('#finder input');
const nav = $('#sidebar'), menu = $('#menu');
menu.onclick = () => menu.setAttribute('aria-expanded', nav.classList.toggle('visible'));
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && nav.classList.contains('visible')) menu.click();
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    finder.open ? finder.close() : $('#search').click();
  }
});
$('#theme').onclick = () => {
  const root = document.documentElement;
  const dark = getComputedStyle(root).colorScheme === 'dark';
  root.dataset.theme = dark ? 'light' : 'dark';
  try { localStorage.verticesTheme = root.dataset.theme; } catch {}
};
$('#search').onclick = () => {
  finder.showModal();
  query.focus();
  query.select();
  query.oninput();
};
finder.onclick = e => { if (e.target === finder) finder.close(); };
finder.querySelector('form').onsubmit = e => {
  if (!e.submitter && $('#results a')) {
    e.preventDefault();
    $('#results a').click();
  }
};
query.onkeydown = e => {
  if (e.key === 'Enter' || e.key === 'ArrowDown') {
    e.preventDefault();
    const first = $('#results a');
    if (first) e.key === 'Enter' ? first.click() : first.focus();
  }
};
query.oninput = () => {
  const terms = query.value.toLowerCase().trim().split(/\s+/);
  const hits = entries.map(([label, heading, href, content]) => {
    const title = (label+' '+heading).toLowerCase();
    const score = terms.map(term => title.includes(term) ? 5 : content.includes(term) ? 1 : 0);
    return { label, heading, href, score:score.includes(0) ? 0 : score.reduce((a,b) => a+b,0) };
  }).filter(r => r.score).sort((a,b) => b.score-a.score).slice(0,12);
  $('#results').replaceChildren(...hits.map(r => {
    const a = document.createElement('a');
    a.href = base+'/'+r.href;
    a.textContent = r.label+'  /  '+r.heading;
    a.onclick = () => finder.close();
    return a;
  }));
  if (!hits.length) $('#results').textContent = 'No results. Try “batch” or “enrollment”.';
};
async function copyText(button,text) {
  const original = button.innerHTML;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = 'Copied!';
  } catch {
    window.prompt('Copy this text', text);
  }
  setTimeout(() => {button.innerHTML = original;},1400);
}
document.querySelectorAll('.copy').forEach(button => {
  button.onclick = () => copyText(button,button.nextElementSibling.textContent);
});
$('#copy-md').onclick = function() {
  copyText(this, $('#raw-markdown').content.textContent);
};
const links = [...document.querySelectorAll('aside nav a')];
function track() {
  let active = links[0];
  for (const link of links) {
    if (document.getElementById(link.hash.slice(1)).getBoundingClientRect().top <= 130) active = link;
  }
  links.forEach(a => a.classList.toggle('active',a===active));
}
window.addEventListener('scroll',track,{passive:true});
track();
