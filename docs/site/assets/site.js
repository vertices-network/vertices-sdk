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

// Keep every example in the Markdown and the no-script page. With JavaScript,
// turn each bold list prefix into a control for the corresponding explanation.
function guideChoices(id, selector) {
  const list = $('#' + id + selector);
  if (!list) return;
  const items = [...list.children];
  const labels = items.map(item => item.querySelector('strong'));
  if (!labels.length || labels.some(label => !label)) return;
  const controls = document.createElement('div');
  controls.setAttribute('role','group');
  controls.setAttribute('aria-labelledby',id);
  controls.className = list.tagName === 'OL' ? 'stages' : 'scenarios';
  const buttons = labels.map((label,i) => {
    const button = document.createElement('button');
    button.textContent = label.textContent;
    label.remove();
    items[i].id = id + '-' + i;
    button.setAttribute('aria-controls',items[i].id);
    button.onclick = () => {
      items.forEach((item,j) => {
        item.hidden = i !== j;
        buttons[j].setAttribute('aria-pressed',String(i === j));
      });
    };
    return button;
  });
  controls.append(...buttons);
  list.classList.add('explanations');
  list.setAttribute('aria-live','polite');
  list.before(controls);
  buttons[0].click();
}
guideChoices('where-it-helps', ' + ul');
guideChoices('choose-your-design', ' + ul');
guideChoices('what-must-survive-a-reset', ' + ul');
guideChoices('how-verification-works', ' + p + ol');
