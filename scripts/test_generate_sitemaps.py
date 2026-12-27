"""Regression tests for the production Pages metadata and sitemap generation."""
import tempfile
import unittest
from pathlib import Path
import xml.etree.ElementTree as ET

from generate_sitemaps import BASE, NS, generate, read_metadata

TRACKER = '<script data-goatcounter="https://example.goatcounter.com/count" async src="//gc.zgo.at/count.js"></script>'


class SitemapTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / "docs").mkdir()
        self.page("index.html", TRACKER)

    def page(self, name, tags=""):
        path = self.root / name
        path.write_text("<html><head>" + tags + "</head><body>Guide</body></html>", encoding="utf-8")
        return path

    def urls(self, name="sitemap.xml"):
        return {el.text for el in ET.parse(self.root / name).iter(f"{{{NS}}}loc")}

    def test_prepare_is_idempotent_and_preserves_matching_metadata(self):
        page = self.page("docs/guide.html")
        existing = self.page("docs/existing.html", f'<link rel="canonical" href="{BASE}docs/existing.html">' + TRACKER)
        before = existing.read_bytes()
        generate(self.root, prepare_docs=True)
        meta = read_metadata(page.read_text(encoding="utf-8"))
        self.assertEqual(meta.canonical, BASE + "docs/guide.html")
        self.assertEqual(meta.goatcounter, read_metadata(TRACKER).goatcounter)
        first = page.read_bytes()
        generate(self.root, prepare_docs=True)
        self.assertEqual(page.read_bytes(), first)
        self.assertEqual(existing.read_bytes(), before)
        self.assertEqual(self.urls("docs/sitemap.xml"), {BASE + "docs/guide.html", BASE + "docs/existing.html"})

    def test_without_prepare_does_not_modify_html_and_excludes_noncanonical_pages(self):
        page = self.page("docs/guide.html")
        verification = self.page("google0123456789abcdef.html")
        excluded = self.page("docs/hidden.html", '<meta name="robots" content="noindex">')
        alias = self.page("docs/alias.html", f'<link rel="canonical" href="{BASE}docs/guide.html">')
        before = {p: p.read_bytes() for p in (page, verification, excluded, alias)}
        generate(self.root)
        self.assertEqual(self.urls(), {BASE, BASE + "docs/guide.html"})
        for p, data in before.items():
            self.assertEqual(p.read_bytes(), data)

    def test_rejects_mismatched_and_duplicate_trackers(self):
        for tags in (TRACKER.replace("example.goatcounter", "other.goatcounter"), TRACKER + TRACKER):
            with self.subTest(tags=tags):
                page = self.page("docs/guide.html", tags)
                before = page.read_bytes()
                with self.assertRaisesRegex(ValueError, "exactly one matching"):
                    generate(self.root, prepare_docs=True)
                self.assertEqual(page.read_bytes(), before)

    def test_a_site_without_a_tracker_gets_canonical_urls_only(self):
        self.page("index.html")
        page = self.page("docs/guide.html")
        generate(self.root, prepare_docs=True)
        meta = read_metadata(page.read_text(encoding="utf-8"))
        self.assertEqual(meta.canonical, BASE + "docs/guide.html")
        self.assertEqual(meta.goatcounter, [])


if __name__ == "__main__":
    unittest.main()
