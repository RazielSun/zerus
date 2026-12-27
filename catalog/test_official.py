"""Reproduce the curated desktop snapshot from a data-only fixture."""

import contextlib
import hashlib
import io
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import official
import release
import review


class Official(unittest.TestCase):
    def setUp(self):
        private = tempfile.TemporaryDirectory()
        self.addCleanup(private.cleanup)
        self.root = Path(private.name).resolve()
        # A standalone source checkout has no Python or build tools.
        for name in ("publishers.json", official.LOCK):
            shutil.copyfile(release.ROOT / name, self.root / name)
        for source in official.document(self.root / official.LOCK)["sources"]:
            name = source["namespace"]
            shutil.copytree(release.ROOT / name, self.root / name)
        self.kiln = self.root / "kiln"

    def test_exact_native_digests_and_reviewed_cards_reproduce_offline(self):
        self.assertEqual(review.audit(self.root)["status"], "reproduced")
        raw = official.export(self.root)
        data = json.loads(raw)
        self.assertEqual(set(data), {"schema", "entries", "withdrawn"})
        self.assertEqual(data["schema"], 1)
        ids = []
        for entry in data["entries"]:
            manifest = entry["manifest"]
            ids.append(manifest["id"])
            self.assertEqual(manifest["id"].partition(".")[0], entry["namespace"])
            self.assertEqual(manifest["id"], entry["listing"]["id"])
            self.assertEqual(manifest["version"], entry["listing"]["version"])
            compact = json.dumps(manifest, separators=(",", ":"), ensure_ascii=False).encode()
            self.assertEqual(hashlib.sha256(compact).hexdigest(), entry["digest"])
        self.assertEqual(ids, sorted(set(ids)))
        self.assertTrue(any(row["id"] == "kiln.batch-watch" and row["version"] == "1.0.0"
                            for row in data["withdrawn"]))
        self.assertTrue(raw.endswith(b"\n"))
        file = self.root / "official.json"
        file.write_bytes(raw)
        args = ["--source", str(self.root), "--check", str(file)]
        self.assertEqual(official.main(args), 0)
        file.write_bytes(raw.rstrip())
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(official.main(args), 1)

    def test_unselected_trees_and_proposals_never_enter_the_snapshot(self):
        original = official.export(self.root)
        (self.root / "proposal").mkdir()
        (self.root / "proposal" / "release.py").write_text("raise SystemExit(42)")
        (self.root / "review.py").write_text("raise SystemExit(42)")
        self.assertEqual(official.export(self.root), original)
        (self.kiln / "manifests" / "proposal-2.0.0.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "every source manifest"):
            official.export(self.root)

    def test_new_listing_text_and_edited_release_require_review(self):
        path = self.kiln / "listings" / "batch-watch.json"
        old = path.read_bytes()
        card = json.loads(old)
        card["locales"][card["defaultLocale"]]["name"] = "New name"
        path.write_bytes(official.encoded(card))
        with self.assertRaisesRegex(ValueError, "differs from"):
            official.export(self.root)
        path.write_bytes(old)
        version = self.kiln / "releases" / "1.0.0" / "review.json"
        version.write_bytes(version.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "inconsistent review"):
            official.export(self.root)

    def test_suspension_removes_offers_but_preserves_withdrawals(self):
        original = json.loads(official.export(self.root))
        path = self.root / "publishers.json"
        registry = review.document(path)
        owner = registry["events"][0]
        registry["events"].append({
            "action": "freeze", "namespace": "kiln", "actor": owner["owner"],
            "subject": owner["owner"], "subjectId": owner["ownerId"], "reviewers": ["reviewer"],
            "evidence": "issue:1", "reason": "Synthetic hold"})
        path.write_bytes(official.encoded(registry))
        held = json.loads(official.export(self.root))
        self.assertFalse(any(row["namespace"] == "kiln" for row in held["entries"]))
        self.assertEqual(original["withdrawn"], held["withdrawn"])

    def test_duplicate_unregistered_linked_and_oversized_inputs_are_rejected(self):
        path = self.root / official.LOCK
        raw = path.read_bytes()
        pin = json.loads(raw)["sources"][0]
        for sources in ([], [pin, pin], [dict(pin, namespace="../elsewhere")],
                        [dict(pin, namespace="unregistered")], [dict(pin, reviewSha256="a" * 64)]):
            path.write_bytes(official.encoded({"schema": 1, "sources": sources}))
            with self.assertRaises(ValueError):
                official.export(self.root)
        path.write_bytes(raw)
        card = self.kiln / "listings" / "batch-watch.json"
        card.rename(self.root / "copy")
        card.symlink_to(self.root / "copy")
        with self.assertRaisesRegex(ValueError, "inventory"):
            official.export(self.root)
        card.unlink()
        card.write_bytes(b"x" * (review.LIMIT + 1))
        with self.assertRaisesRegex(ValueError, "oversized"):
            official.export(self.root)

    def test_output_limits_never_truncate_the_result(self):
        reproduced = official.reproduce(self.root, "kiln")
        with patch.object(official, "reproduce", return_value=reproduced):
            for name in ("MAX_BYTES", "MAX_ENTRIES", "MAX_WITHDRAWN"):
                with patch.object(official, name, 0), self.assertRaises(ValueError):
                    official.export(self.root)
