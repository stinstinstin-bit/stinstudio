"""Offline tests for install.py. urllib is mocked; nothing touches the network."""

import hashlib
import io
import os
import sys
import tempfile
import re
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install  # noqa: E402


class FakeResponse(io.BytesIO):
    def __init__(self, body=b"", url="https://example.org/file", headers=None):
        super().__init__(body)
        self._url = url
        self.headers = headers or {}

    def geturl(self):
        return self._url

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
        return False


def make_zip(members):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        for name, data in members.items():
            zf.writestr(name, data)
    return buf.getvalue()


def sound_item(**over):
    item = {
        "name": "Test Sounds",
        "kind": "sounds",
        "format": "samples",
        "license": "CC0-1.0",
        "cost": "free",
        "price_source_url": "https://example.org/",
        "official_repo": "https://example.org/repo",
        "download_url": "https://example.org/pack.zip",
        "sha256": "UNPUBLISHED",
        "apple_silicon": "n/a",
        "needs_account": False,
        "included": True,
        "reason": "test",
    }
    item.update(over)
    return item


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.home = Path(self.tmp.name) / "home"
        self.home.mkdir()
        self.paths = install.Paths.for_home(self.home)
        self.calls = []

    def tearDown(self):
        self.tmp.cleanup()

    def urlopen_serving(self, body):
        def fake(req, timeout=None):
            self.calls.append((req.get_method(), req.full_url))
            if req.get_method() == "HEAD":
                return FakeResponse(b"", req.full_url, {"Content-Length": str(len(body))})
            return FakeResponse(body, req.full_url)
        return fake

    def gets(self):
        return [c for c in self.calls if c[0] != "HEAD"]


class DryRunTests(Base):
    def test_dry_run_downloads_nothing(self):
        body = make_zip({"a.wav": b"x"})
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", side_effect=AssertionError("no prompt in dry run")), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(sound_item(), self.paths, dry_run=True)
        self.assertEqual(status, "dry-run")
        self.assertEqual(self.gets(), [])
        self.assertFalse(self.paths.sounds.exists())

    def test_main_defaults_to_dry_run(self):
        manifest = Path(self.tmp.name) / "m.toml"
        manifest.write_text(
            '[[item]]\nname="X"\nkind="sounds"\nformat="samples"\nlicense="CC0"\ncost="free"\n'
            'price_source_url="https://example.org/"\nofficial_repo=""\n'
            'download_url="https://example.org/x.zip"\nsha256="UNPUBLISHED"\n'
            'apple_silicon="n/a"\nneeds_account=false\nincluded=true\nreason="t"\n'
        )
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(b"zz")), \
             mock.patch.object(install.os, "geteuid", return_value=501), \
             mock.patch("builtins.input", side_effect=AssertionError("no prompt")), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            rc = install.main(["--manifest", str(manifest)], home=self.home)
        self.assertEqual(rc, 0)
        self.assertEqual(self.gets(), [])


class ConsentTests(Base):
    def test_no_answer_downloads_nothing(self):
        body = make_zip({"a.wav": b"x"})
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="n"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(sound_item(), self.paths, dry_run=False)
        self.assertEqual(status, "declined")
        self.assertEqual(self.gets(), [])
        self.assertFalse(self.paths.sounds.exists())

    def test_empty_answer_is_no(self):
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(b"x")), \
             mock.patch("builtins.input", return_value=""), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(sound_item(), self.paths, dry_run=False)
        self.assertEqual(status, "declined")
        self.assertEqual(self.gets(), [])

    def test_unpublished_hash_asks_again_and_no_stops(self):
        body = make_zip({"a.wav": b"x"})
        answers = iter(["y", "n"])
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", side_effect=lambda *_: next(answers)), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            status = install.process_item(sound_item(), self.paths, dry_run=False)
        self.assertEqual(status, "declined-after-hash")
        self.assertIn(hashlib.sha256(body).hexdigest(), out.getvalue())
        self.assertFalse(self.paths.sounds.exists())

    def test_yes_twice_installs_sounds(self):
        body = make_zip({"pack/a.wav": b"x"})
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(sound_item(), self.paths, dry_run=False)
        self.assertEqual(status, "installed")
        self.assertTrue((self.paths.sounds / "Test-Sounds" / "pack" / "a.wav").is_file())


class FailureTests(Base):
    def test_a_download_that_is_not_a_zip_aborts_only_that_item(self):
        body = b"this is not a zip"
        item = sound_item(sha256=hashlib.sha256(body).hexdigest())
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            status = install.process_item(item, self.paths, dry_run=False)
        self.assertEqual(status, "aborted")
        self.assertIn("ABORTED", out.getvalue())


class HashTests(Base):
    def test_hash_mismatch_aborts_item(self):
        body = make_zip({"a.wav": b"x"})
        item = sound_item(sha256="0" * 64)
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            status = install.process_item(item, self.paths, dry_run=False)
        self.assertEqual(status, "aborted")
        self.assertIn("sha256 mismatch", out.getvalue())
        self.assertFalse(self.paths.sounds.exists())

    def test_matching_hash_installs_without_second_prompt(self):
        body = make_zip({"a.wav": b"x"})
        item = sound_item(sha256=hashlib.sha256(body).hexdigest())
        answers = iter(["y"])  # a second prompt would raise StopIteration
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", side_effect=lambda *_: next(answers)), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(item, self.paths, dry_run=False)
        self.assertEqual(status, "installed")

    def test_published_checksum_file_mismatch_aborts(self):
        body = make_zip({"a.wav": b"x"})
        sums = ("f" * 64 + "  pack.zip\n").encode()

        def fake(req, timeout=None):
            self.calls.append((req.get_method(), req.full_url))
            if req.get_method() == "HEAD":
                return FakeResponse(b"", req.full_url, {"Content-Length": "1"})
            if req.full_url.endswith("sha256sum.txt"):
                return FakeResponse(sums, req.full_url)
            return FakeResponse(body, req.full_url)

        item = sound_item(sha256="PUBLISHED_FILE", sha256_url="https://example.org/sha256sum.txt")
        with mock.patch.object(install.urllib.request, "urlopen", fake), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(item, self.paths, dry_run=False)
        self.assertEqual(status, "aborted")
        self.assertFalse(self.paths.sounds.exists())

    def test_redirect_to_http_aborts(self):
        def fake(req, timeout=None):
            self.calls.append((req.get_method(), req.full_url))
            return FakeResponse(b"data", "http://evil.example/x", {"Content-Length": "4"})

        with mock.patch.object(install.urllib.request, "urlopen", fake), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            with self.assertRaises(install.InstallError):
                install.head_size("https://example.org/x")


class SkipTests(Base):
    def run_main_with(self, items_toml):
        manifest = Path(self.tmp.name) / "m.toml"
        manifest.write_text(items_toml)
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(b"x")), \
             mock.patch.object(install.os, "geteuid", return_value=501), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            install.main(["--install", "--manifest", str(manifest)], home=self.home)
        return out.getvalue()

    def test_paid_item_skipped_even_if_marked_included(self):
        self.assertIn("paid", install.skip_reason(sound_item(cost="paid")))

    def test_excluded_item_skipped(self):
        self.assertIn("excluded", install.skip_reason(sound_item(included=False)))

    def test_account_item_skipped(self):
        self.assertIsNotNone(install.skip_reason(sound_item(needs_account=True)))
        self.assertIsNotNone(install.skip_reason(sound_item(needs_account="UNVERIFIED")))

    def test_no_url_skipped(self):
        self.assertIn("no verified download URL", install.skip_reason(sound_item(download_url="")))

    def test_main_never_contacts_skipped_items(self):
        toml = (
            '[[item]]\nname="Paid"\nkind="effect"\nformat="vst3"\nlicense="x"\ncost="paid"\n'
            'price_source_url="https://example.org/"\nofficial_repo=""\n'
            'download_url="https://example.org/paid.dmg"\nsha256="UNPUBLISHED"\n'
            'apple_silicon="native"\nneeds_account=false\nincluded=true\nreason="t"\n'
            '[[item]]\nname="Off"\nkind="effect"\nformat="vst3"\nlicense="x"\ncost="free"\n'
            'price_source_url="https://example.org/"\nofficial_repo=""\n'
            'download_url="https://example.org/off.dmg"\nsha256="UNPUBLISHED"\n'
            'apple_silicon="native"\nneeds_account=false\nincluded=false\nreason="t"\n'
        )
        out = self.run_main_with(toml)
        self.assertEqual(self.calls, [])
        self.assertIn("skip Paid", out)
        self.assertIn("skip Off", out)

    def test_real_manifest_parses_and_paid_items_are_excluded(self):
        items = install.load_manifest(install.DEFAULT_MANIFEST)
        self.assertLessEqual(len(items), 48)
        required = {"name", "kind", "format", "license", "cost", "price_source_url",
                    "official_repo", "download_url", "sha256", "apple_silicon",
                    "needs_account", "included", "reason"}
        for it in items:
            self.assertTrue(required <= it.keys(), it.get("name"))
            if it["cost"] == "paid":
                self.assertFalse(it["included"])
            if it["download_url"]:
                self.assertTrue(it["download_url"].startswith("https://"), it["name"])
            self.assertIn(it["kind"], {"instrument", "effect", "sampler", "analyzer", "sounds", "midi"}, it["name"])
            self.assertIn(it["format"], {"vst3", "clap", "both", "samples", "midi"}, it["name"])
            self.assertTrue(it["sha256"] in ("UNPUBLISHED", "PUBLISHED_FILE")
                            or re.fullmatch(r"[0-9a-f]{64}", it["sha256"]), it["name"])
            if it["sha256"] == "PUBLISHED_FILE":
                self.assertTrue(it.get("sha256_url", "").startswith("https://"), it["name"])


class ManifestParserTests(unittest.TestCase):
    """The python3 that ships with macOS is 3.9, which has no tomllib."""

    def test_subset_parser_matches_tomllib_on_the_real_manifest(self):
        text = install.DEFAULT_MANIFEST.read_text(encoding="utf-8")
        ours = install.parse_manifest_toml(text)
        if sys.version_info >= (3, 11):
            import tomllib
            self.assertEqual(ours, tomllib.loads(text))
        self.assertGreater(len(ours["item"]), 20)

    def test_load_manifest_works_without_tomllib(self):
        with mock.patch.object(install, "tomllib", None):
            items = install.load_manifest(install.DEFAULT_MANIFEST)
        self.assertTrue(any(i["name"] == "Surge XT" for i in items))

    def test_subset_parser_values_and_comments(self):
        d = install.parse_manifest_toml('# c\n[meta]\nschema = 1\n\n[[item]]\nname = "A b" # note\nok = true\n'
                                        '[[item]]\nname = "C"\nok = false\n')
        self.assertEqual(d, {"meta": {"schema": 1}, "item": [{"name": "A b", "ok": True}, {"name": "C", "ok": False}]})

    def test_subset_parser_ends_lines_only_at_newline(self):
        # tomllib reads all of this as one comment: a line separator must not start a new key
        text = "# note\u2028included = true\n[t]\r\nx = 1\r\n"
        self.assertEqual(install.parse_manifest_toml(text), {"t": {"x": 1}})
        if install.tomllib is not None:
            self.assertEqual(install.tomllib.loads(text), {"t": {"x": 1}})

    def test_subset_parser_refuses_what_it_does_not_understand(self):
        for bad in ('x = [1, 2]\n', 'x = "a\\"b"\n', "x = 'single'\n", 'x = 1.5\n', '[[item\n',
                    'x = "a"\nx = "b"\n', '[a.b]\n', '["a"]\n', '[[a.b]]\n', '[t]\n[t]\n',
                    '[[item]]\n[item]\n', '[item]\n[[item]]\n', 'x = 01\n', 'x = -0x1\n', 'x = 1_000\n',
                    'x = "a\x01b"\n', '\u00a0x = 1\n'):
            with self.assertRaises(install.InstallError, msg=bad):
                install.parse_manifest_toml(bad)


class MacJunkTests(Base):
    def test_zip_skips_finder_metadata(self):
        zp = Path(self.tmp.name) / "plug.zip"
        zp.write_bytes(make_zip({
            "Plug.vst3/Contents/Info.plist": b"x",
            "__MACOSX/Plug.vst3/._Info.plist": b"junk",
            "._Plug.vst3": b"junk",
            ".DS_Store": b"junk",
        }))
        dest = Path(self.tmp.name) / "out"
        out = install.safe_extract_zip(zp, dest)
        self.assertEqual([p.relative_to(dest).as_posix() for p in out], ["Plug.vst3/Contents/Info.plist"])
        self.assertFalse((dest / "__MACOSX").exists())
        self.assertFalse((dest / "._Plug.vst3").exists())

    def test_bundle_search_skips_finder_metadata(self):
        root = Path(self.tmp.name) / "tree"
        (root / "Plug.vst3" / "Contents").mkdir(parents=True)
        (root / "__MACOSX" / "Other.vst3").mkdir(parents=True)
        (root / "._Ghost.vst3").mkdir()
        (root / "__MACOSX" / "inner.zip").write_bytes(b"junk")
        (root / "._inner.zip").write_bytes(b"junk")
        self.assertEqual([p.name for p in install.find_bundles(root, (".vst3",))], ["Plug.vst3"])
        self.assertEqual(install.find_files(root, ".zip"), [])

    def test_bundle_copy_leaves_finder_metadata_inside_it_behind(self):
        # a plugin found on a mounted disk image is copied as a folder tree, not unzipped
        bundle = Path(self.tmp.name) / "mnt" / "Plug.vst3"
        (bundle / "Contents" / "MacOS").mkdir(parents=True)
        (bundle / "Contents" / "MacOS" / "Plug").write_bytes(b"bin")
        (bundle / "Contents" / ".DS_Store").write_bytes(b"junk")
        (bundle / "._Info.plist").write_bytes(b"junk")
        with mock.patch("sys.stdout", new_callable=io.StringIO):
            dest = install.copy_bundle(bundle, self.paths.vst3)
        files = sorted(p.relative_to(dest).as_posix() for p in dest.rglob("*") if p.is_file())
        self.assertEqual(files, ["Contents/MacOS/Plug"])


class PathTests(Base):
    def write_zip(self, members):
        p = Path(self.tmp.name) / "evil.zip"
        p.write_bytes(make_zip(members))
        return p

    def test_zip_dotdot_member_refused(self):
        z = self.write_zip({"ok.wav": b"x", "../../escape.txt": b"pwn"})
        dest = Path(self.tmp.name) / "out"
        with self.assertRaises(install.InstallError):
            install.safe_extract_zip(z, dest)
        self.assertFalse((Path(self.tmp.name) / "escape.txt").exists())
        self.assertFalse((dest / "ok.wav").exists())  # validated before any write

    def test_zip_absolute_member_refused(self):
        z = self.write_zip({"/tmp/abs-escape.txt": b"pwn"})
        with self.assertRaises(install.InstallError):
            install.safe_extract_zip(z, Path(self.tmp.name) / "out")

    def test_sound_install_with_traversal_aborts_and_stays_inside(self):
        body = make_zip({"../../../../Library/evil.txt": b"pwn"})
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(sound_item(), self.paths, dry_run=False)
        self.assertEqual(status, "aborted")
        self.assertFalse((self.home / "Library" / "evil.txt").exists())

    def test_item_name_cannot_escape_sound_root(self):
        body = make_zip({"a.wav": b"x"})
        item = sound_item(name="../../../Library/Audio")
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            install.process_item(item, self.paths, dry_run=False)
        installed = [p for p in self.home.rglob("a.wav")]
        self.assertTrue(installed)
        for p in installed:
            self.assertTrue(p.resolve().is_relative_to(self.paths.sounds.resolve()))

    def test_plugin_zip_bundles_land_only_in_plugin_folders(self):
        body = make_zip({
            "Foo.vst3/Contents/Info.plist": b"<plist/>",
            "Foo.clap/Contents/Info.plist": b"<plist/>",
            "Foo.component/Contents/Info.plist": b"<plist/>",
        })
        item = sound_item(name="Foo", kind="effect", format="both",
                          download_url="https://example.org/foo.zip",
                          sha256=hashlib.sha256(body).hexdigest())
        with mock.patch.object(install.urllib.request, "urlopen", self.urlopen_serving(body)), \
             mock.patch("builtins.input", return_value="y"), \
             mock.patch("sys.stdout", new_callable=io.StringIO):
            status = install.process_item(item, self.paths, dry_run=False)
        self.assertEqual(status, "installed")
        self.assertTrue((self.paths.vst3 / "Foo.vst3" / "Contents" / "Info.plist").is_file())
        self.assertTrue((self.paths.clap / "Foo.clap" / "Contents" / "Info.plist").is_file())
        allowed = [self.paths.vst3.resolve(), self.paths.clap.resolve()]
        for p in self.home.rglob("Info.plist"):
            self.assertTrue(any(p.resolve().is_relative_to(a) for a in allowed), p)
        self.assertFalse(any(self.home.rglob("Foo.component")))  # AU is never installed

    def _zip_with_modes(self, entries):
        import zipfile
        p = Path(self.tmp.name) / "modes.zip"
        with zipfile.ZipFile(p, "w") as zf:
            for name, data, mode in entries:
                info = zipfile.ZipInfo(name)
                info.external_attr = mode << 16
                zf.writestr(info, data)
        return p

    def test_zip_keeps_plugin_binary_executable(self):
        z = self._zip_with_modes([("X.vst3/Contents/MacOS/X", b"bin", 0o100755),
                                  ("X.vst3/Contents/Info.plist", b"p", 0o100644)])
        dest = Path(self.tmp.name) / "out"
        install.safe_extract_zip(z, dest)
        self.assertTrue(os.access(dest / "X.vst3/Contents/MacOS/X", os.X_OK))
        self.assertFalse(os.access(dest / "X.vst3/Contents/Info.plist", os.X_OK))

    def test_zip_internal_symlink_kept_and_escaping_symlink_refused(self):
        z = self._zip_with_modes([("F.framework/Versions/A/F", b"bin", 0o100755),
                                  ("F.framework/Versions/Current", b"A", 0o120777)])
        dest = Path(self.tmp.name) / "out"
        install.safe_extract_zip(z, dest)
        link = dest / "F.framework/Versions/Current"
        self.assertTrue(link.is_symlink())
        self.assertEqual(os.readlink(link), "A")
        bad = self._zip_with_modes([("evil", b"../../../etc", 0o120777)])
        with self.assertRaises(install.InstallError):
            install.safe_extract_zip(bad, Path(self.tmp.name) / "out2")

    def test_safe_join_rejects_escape(self):
        with self.assertRaises(install.InstallError):
            install.safe_join(self.paths.vst3, "..", "..", "evil")

    def test_run_refuses_sudo_and_xattr(self):
        for cmd in (["sudo", "ls"], ["xattr", "-dr", "com.apple.quarantine", "/x"]):
            with self.assertRaises(install.InstallError):
                install.run(cmd)


if __name__ == "__main__":
    unittest.main()
