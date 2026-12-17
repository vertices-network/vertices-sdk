"""Check the exact set of files to be uploaded, including project-relative URLs."""
import json
import re
from html.parser import HTMLParser
from urllib.parse import unquote, urlsplit

from build import DIAGRAMS, FLOWS, SEQUENCES, OUT, PAGES, URL, WIDGETS, route


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.links = []
        self.ids = set()
        self.figures = 0
        self.feed(path.read_text())
        self.close()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        for key in ('href', 'src', 'data-url'):
            if key in attrs:
                self.links.append(attrs[key])
        if 'id' in attrs:
            assert attrs['id'] not in self.ids, attrs['id']
            self.ids.add(attrs['id'])
        if tag == 'figure':
            self.figures += 1


pages = {OUT/route(k): Page(OUT/route(k)) for k in PAGES}
for slug, (widgets, _) in WIDGETS.items():
    for widget in widgets.values():
        assert widget in pages[OUT/route(slug)].ids, (slug, widget)
for path, page in pages.items():
    for href in page.links:
        link = urlsplit(href)
        if link.scheme == 'https':
            continue
        assert not link.scheme and not link.netloc and not link.path.startswith('/'), href
        dest = (path.parent/unquote(link.path)).resolve() if link.path else path
        assert dest.is_relative_to(OUT) and dest.is_file(), (path, href)
        if link.fragment:
            assert unquote(link.fragment) in pages[dest].ids, (path, href)
assert sum(p.figures for p in pages.values()) == len(DIAGRAMS) + len(FLOWS) + len(SEQUENCES)
assert set(p.stem for p in (OUT.parent.parent/'docs').glob('*.md')) == set(PAGES)
manifest = json.loads((OUT/'sdk.json').read_text())
for entry in manifest['rustdoc'].values():
    path = OUT/entry.removeprefix(URL+'/')
    links = Page(path).links
    for target in ('assets/rustdoc.css', 'assets/brand.css', 'assets/vertices-network.png', 'index.html'):
        assert any((path.parent/link).resolve() == OUT/target for link in links), (path, target)
index = (OUT/'llms.txt').read_text()
full = (OUT/'llms-full.txt').read_text()
assert set(manifest['guides']) == set(PAGES.values())
for group in ('guides', 'rustdoc', 'unsigned_vectors'):
    for url in manifest[group].values():
        assert url.startswith(URL+'/')
        file = OUT/url.removeprefix(URL+'/')
        assert file.is_file(), file
        if group == 'guides':
            assert url in index and file.read_text() in full, file
for link in re.findall(r'\]\(([^)\s]+)\)', full):
    if link.startswith(URL+'/'):
        assert (OUT/link.removeprefix(URL+'/').split('#')[0]).is_file(), link
print('Site navigation, anchors, diagrams, agent exports and vector URLs passed')
