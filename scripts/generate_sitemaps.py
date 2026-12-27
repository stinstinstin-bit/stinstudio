"""Generate sitemap files from the static Pages artifact."""
from argparse import ArgumentParser
from html import escape
from html.parser import HTMLParser
from pathlib import Path
import re
from urllib.parse import quote
import xml.etree.ElementTree as ET

BASE = "https://stinstinstin-bit.github.io/stinstudio/"
NS = "http://www.sitemaps.org/schemas/sitemap/0.9"

class Metadata(HTMLParser):
    def __init__(self):
        super().__init__()
        self.noindex = False
        self.canonical = None
        self.goatcounter = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "meta" and (attrs.get("name") or "").lower() in {"robots", "googlebot"}:
            directives = (attrs.get("content") or "").lower().replace(",", " ").split()
            self.noindex |= "noindex" in directives or "none" in directives
        if tag == "link" and "canonical" in (attrs.get("rel") or "").lower().split():
            self.canonical = attrs.get("href")
        if tag == "script" and "data-goatcounter" in attrs:
            self.goatcounter.append((attrs["data-goatcounter"], attrs.get("src")))

def read_metadata(html):
    meta = Metadata()
    meta.feed(html)
    return meta

def prepare_doc(page, html, meta, url, tracker):
    tags = []
    if not meta.canonical:
        tags.append(f'<link rel="canonical" href="{escape(url, quote=True)}">')
    if tracker and not meta.goatcounter:
        endpoint, src = tracker
        tags.append(f'<script data-goatcounter="{escape(endpoint, quote=True)}" async src="{escape(src, quote=True)}"></script>')
    elif meta.goatcounter != ([tracker] if tracker else []):
        raise ValueError(f"{page}: expected exactly one matching GoatCounter tracker")
    if tags:
        head, separator, body = html.partition("</head>")
        if not separator:
            raise ValueError(f"{page}: missing closing head tag")
        page.write_text(head + "".join(f"  {tag}\n" for tag in tags) + separator + body, encoding="utf-8")

def generate(root, prepare_docs=False):
    tracker = None
    if prepare_docs:
        trackers = read_metadata((root / "index.html").read_text(encoding="utf-8")).goatcounter
        if len(trackers) > 1 or not all(all(t) for t in trackers):
            raise ValueError("Expected at most one GoatCounter tracker, with an endpoint and script URL on the Pages homepage")
        tracker = trackers[0] if trackers else None
    urls = []
    docs = []
    for page in sorted(root.rglob("*.html")):
        relative = page.relative_to(root)
        if page.name in {"404.html", "500.html"} or any(p.startswith(".") for p in relative.parts):
            continue
        if re.fullmatch(r"google[0-9a-f]{16}\.html", page.name):
            # Keep Search Console ownership verification deployed, not indexed via sitemap.
            continue
        path = relative.as_posix()
        if page.name == "index.html":
            path = path[:-len("index.html")]
        url = BASE + quote(path, safe="/")
        html = page.read_text(encoding="utf-8")
        meta = read_metadata(html)
        if meta.noindex or (meta.canonical and meta.canonical != url):
            continue
        urls.append(url)
        if relative.parts[0] == "docs":
            docs.append(url)
            if prepare_docs:
                prepare_doc(page, html, meta, url, tracker)

    for target, entries in [(root / "sitemap.xml", urls), (root / "docs/sitemap.xml", docs)]:
        if not entries:
            raise ValueError(f"No indexable pages for {target}")
        ET.register_namespace("", NS)
        tree = ET.Element(f"{{{NS}}}urlset")
        for url in sorted(set(entries)):
            ET.SubElement(ET.SubElement(tree, f"{{{NS}}}url"), f"{{{NS}}}loc").text = url
        ET.indent(tree, space="  ")
        ET.ElementTree(tree).write(target, encoding="utf-8", xml_declaration=True)
        assert len(ET.parse(target).getroot()) == len(set(entries))
        print(f"{target}: {len(set(entries))} URLs")

if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?", type=Path, default=Path(__file__).resolve().parents[1] / "site")
    parser.add_argument("--prepare-docs", action="store_true", help="Add production metadata to the assembled Pages artifact")
    args = parser.parse_args()
    generate(args.root, prepare_docs=args.prepare_docs)
