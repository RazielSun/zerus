"""Offline operator checks. The native suite separately exercises signatures and pins."""

import argparse
import json
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

import pages
import release
from pages import digest, encoded, read


class Pages(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.sources = self.base / "input"
        self.sources.mkdir()
        self.target = self.sources / "kiln.json"
        self.target.write_bytes(b"publisher bytes")
        self.pub = {"namespace": "kiln", "key": "1" * 64, "sha256": digest(read(self.target))}
        self.args = argparse.Namespace(hgs=self.base / "hgs", action="prepare", pins=self.base / "pins",
                                       key="2" * 64, sources=self.sources, cache=self.base / "cache",
                                       issued_at=int(time.time()) - 10, expires_at=int(time.time()) + 600,
                                       previous=None, to=self.base / "export")
        self.pin()
        self.addCleanup(setattr, release, "HGS", release.HGS)
        self.offered = {"id": "kiln.fleet-pulse", "version": "1.0.0", "digest": "3" * 64}
        self.withdrawn = {"id": "kiln.early", "version": "1.0.0", "digest": "4" * 64}
        self.reviewed = {"packages": [{**self.offered, "permissions": []}], "withdrawn": [self.withdrawn]}
        self.receipt = {"namespace": "kiln", "publisherKey": self.pub["key"], "sequence": 8,
                        "expiresAt": self.args.expires_at + 100, "packages": [self.offered],
                        "withdrawn": [self.withdrawn]}
        for mocked in (patch.object(pages.review, "inspect_namespace", return_value=self.reviewed),
                       patch.object(pages, "verify", side_effect=self.verify)):
            mocked.start()
            self.addCleanup(mocked.stop)

    def pin(self):
        self.args.pins.write_bytes(encoded({"schema": 1, "publishers": [self.pub]}))

    def verify(self, raw, tool, action, *rest):
        if tool == "catalog":
            self.assertEqual((action, rest), ("verify-target", ("kiln", self.pub["key"])))
            return self.receipt
        return {"sha256": digest(raw), "historyOnly": action == "prior", "index": json.loads(raw)}

    def prepare(self):
        self.args.action = "prepare"
        result = pages.run(self.args)
        self.args.root = Path(result["file"])
        self.args.sequence = result["sequence"]
        self.args.expect_sha256 = result["sha256"]
        self.args.action = "export"
        return result

    def previous(self):
        self.args.previous = [str(self.args.root), str(self.args.sequence), self.args.expect_sha256]

    def test_self_contained_export_has_no_unreferenced_objects_or_overwrite(self):
        self.assertEqual(self.prepare()["reusedPages"], 0)
        self.assertEqual(self.prepare()["reusedPages"], 3)
        (self.args.cache / "pages" / "unrelated").write_bytes(b"other")
        result = pages.run(self.args)
        self.assertEqual(result["counts"], dict(offers=1, withdrawals=1, history=1))
        self.assertEqual(read(Path(result["file"])), read(self.args.root))
        self.assertEqual(len(list((self.args.to / "pages").iterdir())), 3)
        self.assertEqual(read(self.args.to / "catalogs" / (self.pub["sha256"] + ".json")), read(self.target))
        with self.assertRaises(FileExistsError):
            pages.run(self.args)

    def test_wrong_trust_and_changed_review(self):
        for mutation in ({"publisherKey": "a" * 64}, {"namespace": "different"}, {"withdrawn": []},
                         {"expiresAt": self.args.expires_at - 1}, {"packages": []}):
            with self.subTest(mutation=mutation), patch.dict(self.receipt, mutation), self.assertRaises(ValueError):
                self.prepare()
        self.args.key = self.pub["key"]
        with self.assertRaises(ValueError):
            self.prepare()

    def test_changed_source_and_cache_fail_closed(self):
        self.prepare()
        self.target.write_bytes(b"different bytes")
        with self.assertRaises(ValueError):
            self.prepare()
        self.target.write_bytes(b"publisher bytes")
        page = next((self.args.cache / "pages").iterdir())
        page.write_bytes(b"modified")
        with self.assertRaises(ValueError):
            self.prepare()
        self.args.action = "export"
        with self.assertRaises(ValueError):
            pages.run(self.args)
        self.assertFalse(self.args.to.exists())
        self.previous()
        with self.assertRaises(ValueError):
            self.prepare()

    def test_signed_root_cannot_replace_independent_withdrawals(self):
        self.prepare()
        root = json.loads(read(self.args.root))
        root["withdrawals"] = {"pages": [], "count": 0}
        self.args.root.write_bytes(encoded(root))
        self.args.expect_sha256 = digest(read(self.args.root))
        with self.assertRaisesRegex(ValueError, "independently reproduced"):
            pages.run(self.args)

    def test_freeze_retains_original_edition_and_history_without_new_input(self):
        self.prepare()
        self.previous()
        self.target.unlink()
        for status in ("frozen", "retired"):
            registry = {"kiln": pages.publishers.Publisher("tester", 100, status=status)}
            with patch.object(pages.publishers, "load", return_value=registry):
                result = self.prepare()
                self.assertEqual(result["sequence"], 2)
                self.assertEqual(result["reusedPages"], 3)
                current = json.loads(read(self.args.root))
                self.assertEqual(current["publishers"][0]["status"], status)
                self.assertEqual(current["previous"], self.args.previous[2])
                self.assertEqual(pages.run(self.args)["counts"]["history"], 1)
                self.args.to = self.base / "export2"
                with patch.dict(self.pub, sha256="6" * 64), self.assertRaises(ValueError):
                    self.pin()
                    self.prepare()
                self.pin()

    def test_pins_change_during_export_withholds_root(self):
        self.prepare()
        original = pages.write_once

        def changed(path, data):
            self.pub["key"] = "9" * 64
            self.pin()
            return original(path, data)

        with patch.object(pages, "write_once", side_effect=changed), self.assertRaises(ValueError):
            pages.run(self.args)
        self.assertFalse((self.args.to / "index.json").exists())

    def test_symlink_cannot_substitute_a_cached_page(self):
        self.prepare()
        page = next((self.args.cache / "pages").iterdir())
        backup = self.base / "backup"
        page.rename(backup)
        try:
            page.symlink_to(backup)
        except OSError:
            self.skipTest("symlinks unavailable")
        with self.assertRaises(ValueError):
            pages.run(self.args)


if __name__ == "__main__":
    unittest.main()
