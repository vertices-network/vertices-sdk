"""Generate the static site from the same Markdown that GitHub displays."""
import base64
import csv
import json
import os
import re
import shutil
import subprocess
from html import escape
from pathlib import Path
from string import Template
from urllib.parse import urlsplit

from markdown_it import MarkdownIt
from markdown_it.token import Token
from pygments import highlight
from pygments.formatters import HtmlFormatter
from pygments.lexers import get_lexer_by_name
from pygments.util import ClassNotFound

from diagrams import DIAGRAMS, FLOWS, diagram, sequence
from icons import ICONS

HERE = Path(__file__).resolve().parent
DOCS = HERE.parent
ROOT = DOCS.parent
TARGET = Path(os.environ.get('CARGO_TARGET_DIR', 'target')).resolve()
OUT = ROOT / 'target/site'
REPO = 'https://github.com/vertices-network/vertices-sdk'
REV = subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip()
URL = os.environ.get('DOCS_URL', 'https://docs.vertices.network').rstrip('/')
if urlsplit(URL).scheme not in ('http', 'https') or not urlsplit(URL).netloc:
    raise ValueError('Specify an absolute DOCS_URL')
GROUPS = [
    ('book', 'Get started', {'index':'Overview', 'quickstart':'Quickstart', 'security':'Security model'}),
    ('lab', 'Interactive tools', {'merkle':'Merkle explorer','inspector':'Observation inspector','benchmarks':'Benchmark explorer'}),
    ('box', 'Protocol', {'batch':'Wire format & batches', 'hybrid':'Hybrid signing', 'batch-anchor':'Base anchoring', 'observation-flow':'Singleton flow'}),
    ('code', 'Developers', {'embedded':'Embedded integration','base-sepolia':'Base Sepolia','api':'API reference','agents':'AI agents'}),
]
PAGES = {k:v for _,_,group in GROUPS for k,v in group.items()}
TEMPLATE = Template((HERE/'page.html').read_text())
TOOLS = {'index':'tree','merkle':'tree','inspector':'inspector','benchmarks':'benchmarks'}
WIDGETS = {'index':'explore-a-merkle-proof','merkle':'reconstruct-the-root','inspector':'inspect-the-signature','benchmarks':'compare-memory-modes'}

def route(key):
    return 'index.html' if key == 'index' else f'{key}/index.html'

def convert_links(text, base, raw=False):
    def link(match):
        href = match[1]
        path, sep, frag = href.partition('#')
        if path.startswith('../'):
            file = (DOCS / path).resolve()
            if not file.is_relative_to(ROOT) or not file.exists():
                raise ValueError(href)
            dest = f'{REPO}/{"tree" if file.is_dir() else "blob"}/{REV}/{file.relative_to(ROOT)}'
        elif path in ('llms.txt', 'llms-full.txt', 'sdk.json'):
            dest = f'{base}/{path}'
        elif path.endswith('.md') and '://' not in path:
            key = path[:-3]
            if key not in PAGES:
                raise ValueError(href)
            dest = f'{base}/{path if raw else route(key)}'
        else:
            return match[0]
        return f']({dest}{sep}{frag})'
    return re.sub(r'\]\(([^)\s]+)\)', link, text)

def crate_list(base, crates):
    return '<ul class="apis">' + ''.join(
        f'<li><a href="{base}/{path}">{name} ↗</a></li>' for name,path in crates.items()) + '</ul>'

def render(slug, base, source, crates):
    md = MarkdownIt().enable('table')
    toc = []
    def fence(tokens, i, *_):
        token = tokens[i]
        lang = token.info.strip()
        if lang == 'mermaid':
            return sequence() if slug == 'batch-anchor' else diagram(FLOWS[slug])
        try:
            code = highlight(token.content, get_lexer_by_name(lang), HtmlFormatter(nowrap=True))
        except ClassNotFound:
            code = escape(token.content)
        return f'<div class="snippet"><button class="copy" aria-label="Copy code">{ICONS["copy"]}</button><pre><code>{code}</code></pre></div>'
    md.renderer.rules['fence'] = fence
    tokens = md.parse(convert_links(source, base))
    parts = []
    for i, t in enumerate(tokens):
        if t.type != 'heading_open':
            continue
        label = tokens[i+1].content
        anchor = re.sub(r'[^a-z0-9 -]', '', label.lower()).replace(' ', '-')
        t.attrSet('id', anchor)
        if slug == 'index' and t.tag == 'h1':
            t.attrSet('class', 'headline')
        if t.tag == 'h2':
            toc.append(f'<a href="#{anchor}">{escape(label)}</a>')
        extra = ''
        key = f'{slug}:{anchor}'
        if key in DIAGRAMS:
            extra = diagram(DIAGRAMS[key])
        if slug != 'index' and anchor == WIDGETS.get(slug):
            extra = widget(slug)
        if key == 'api:rust-libraries':
            extra = crate_list(base, crates)
        if extra:
            parts.append((i+3, extra))
    if slug == 'index':
        ends = [i+1 for i,t in enumerate(tokens) if t.type == 'paragraph_close']
        parts += [(ends[0], '<div class="cta"><a href="./quickstart/index.html">Get started <span>→</span></a><a href="./batch/index.html">Explore the protocol</a></div>'),
                  (ends[1], widget(slug))]
    for pos,html in sorted(parts, reverse=True):
        token = Token('html_block', '', 0, content=html)
        tokens.insert(pos, token)
    return md.renderer.render(tokens, md.options, {}), ''.join(toc)

def widget(slug):
    return f'<div class="lab" id="{TOOLS[slug]}"><p>Loading interactive tool…</p></div><noscript>Enable JavaScript for the interactive tool.</noscript>'

def navigation(slug, base):
    nav = ''
    for icon, name, group in GROUPS:
        if slug in group:
            title = name
        nav += f'<details open><summary>{ICONS[icon]}{name}</summary>'
        for key,label in group.items():
            current = ' aria-current="page"' if key == slug else ''
            nav += f'<a href="{base}/{route(key)}"{current}>{escape(label)}</a>'
        nav += '</details>'
    keys = list(PAGES)
    i = keys.index(slug)
    pager = ''
    for n,tag in [(i-1,'← Previous'),(i+1,'Next →')]:
        if 0 <= n < len(keys):
            k = keys[n]
            pager += f'<a href="{base}/{route(k)}"><small>{tag}</small>{escape(PAGES[k])}</a>'
    return nav,title,pager

def publish_rustdoc():
    """Add the site theme only to the published copy, preserving standalone cargo doc."""
    dest = OUT/'api/rust'
    shutil.copytree(TARGET/'doc', dest, ignore=shutil.ignore_patterns('.*'))
    for page in dest.rglob('*.html'):
        html = page.read_text()
        if 'name="generator" content="rustdoc"' not in html:
            continue
        base = os.path.relpath(OUT, page.parent)
        styles = (
            f'<link rel="stylesheet" href="{base}/assets/brand.css">'
            f'<link rel="stylesheet" href="{base}/assets/rustdoc.css">'
            f'<link rel="icon" href="{base}/assets/favicon.ico">'
        )
        home = (
            f'<a class="vertices-home" href="{base}/index.html">'
            f'<img src="{base}/assets/vertices-network.png" alt="Vertices Network docs"></a>'
        )
        html = html.replace('</head>', styles + '</head>', 1)
        sidebar = '<nav class="sidebar">'
        page.write_text(html.replace(sidebar, sidebar + home, 1))


def build():
    if OUT.exists():
        shutil.rmtree(OUT)
    shutil.copytree(HERE/'assets', OUT/'assets')
    publish_rustdoc()
    crates = {p.parent.name.replace('_','-'):str(p.relative_to(OUT)) for p in sorted(OUT.glob('api/rust/vertices_*/index.html'))}
    if 'vertices-core' not in crates:
        raise ValueError('Build Rustdoc first')
    wasm = TARGET/'wasm32-unknown-unknown/release/examples/playground.wasm'
    # Inline locally built data so the tools also work on file:// and under a project subpath.
    data = base64.b64encode(wasm.read_bytes()).decode()
    (OUT/'assets/sdk.js').write_text(f'const sdkBytes = "{data}";')
    capture = ROOT/'benchmarks/results/esp32-c6-pico-160mhz-compare.csv'
    rows = list(csv.reader(capture.read_text().splitlines()))
    assert rows[0][3]=='compare' and rows[-1][:2]==['done','0'] and len(rows)==74
    runs = [[row[1], *map(int,row[2:])] for row in rows[1:-1]]
    (OUT/'assets/trials.js').write_text(f'const stackBytes={int(rows[0][2])}, trials={json.dumps(runs)};')
    search, exports = [], {}
    for slug,label in PAGES.items():
        base = '.' if slug=='index' else '..'
        source = (DOCS/f'{slug}.md').read_text()
        title = source.splitlines()[0][2:]
        description = ' '.join(source.split('\n\n')[1].split())
        body,toc = render(slug,base,source,crates)
        nav,group,pager = navigation(slug,base)
        scripts = ''
        if slug in TOOLS:
            datafile = 'trials' if slug=='benchmarks' else 'sdk'
            scripts = ''.join(f'<script defer src="{base}/assets/{s}.js"></script>' for s in (datafile,'tools'))
        raw = convert_links(source,URL,True)
        if slug=='api':
            raw = raw.replace('## Rust libraries','## Rust libraries\n\n'+'\n'.join(f'- [{k}]({URL}/{v})' for k,v in crates.items()))
        html = TEMPLATE.substitute(**ICONS,markdown=escape(raw),title=escape(title),description=escape(description),base=base,
            repo=REPO,group=group,nav=nav,toc=toc,body=body,pager=pager,slug=slug,tools=scripts,mdurl=f'{base}/{slug}.md')
        path = OUT/route(slug)
        path.parent.mkdir(exist_ok=True,parents=True)
        path.write_text(html)
        exports[label] = f'{URL}/{slug}.md'
        (OUT/f'{slug}.md').write_text(raw)
        for part in re.split(r'\n(?=## )',source):
            heading = part.splitlines()[0].lstrip('# ')
            anchor = re.sub('[^a-z0-9 -]', '', heading.lower()).replace(' ', '-')
            search.append([label,heading,route(slug)+'#'+anchor,part.lower()])
    search += [['Rust API',k,v,k.replace('-','_')] for k,v in crates.items()]
    for path in sorted(OUT.glob('api/rust/vertices_*/**/*.html')):
        parts = path.name.split('.')
        if len(parts) == 3 and parts[0] in ('struct','fn','trait','enum','constant'):
            name = '::'.join((*path.parent.relative_to(OUT/'api/rust').parts, parts[1]))
            search.append(['Rust API', name, str(path.relative_to(OUT)), parts[0]])
    (OUT/'assets/search.js').write_text('const entries='+json.dumps(search)+';')
    prefix = f'# Vertices SDK\n\n> Device observations and selective disclosure. Source revision {REV}.\n\n'
    (OUT/'llms.txt').write_text(prefix+'## Guides\n\n'+''.join(f'- [{k}]({v})\n' for k,v in exports.items())+f'\n[All guides]({URL}/llms-full.txt)\n')
    (OUT/'llms-full.txt').write_text(prefix+'\n\n'.join((OUT/f'{slug}.md').read_text() for slug in PAGES))
    vectors = {}
    for fixture in sorted((ROOT/'crates/vertices-core/tests/fixtures').glob('*.hex')):
        shutil.copy(fixture,OUT)
        vectors[fixture.stem] = URL+'/'+fixture.name
    manifest = dict(revision=REV,guides=exports,rustdoc={k:f'{URL}/{v}' for k,v in crates.items()},unsigned_vectors=vectors)
    (OUT/'sdk.json').write_text(json.dumps(manifest,indent=2)+'\n')
    print(f'{len(PAGES)} guides, {len(crates)} Rust libraries → {OUT}')

if __name__ == '__main__':
    build()
