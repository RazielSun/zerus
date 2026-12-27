"""Rehearse mirror promotions against disposable local repositories only."""

import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import sync
from sync import official, release


def git(root, *args):
    return subprocess.check_output(
        ["git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Test",
         "-c", "user.email=test.invalid", "-c", "commit.gpgSign=false", *args],
        cwd=root, text=True).strip()


def commit(repo):
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", "Synthetic data")
    return git(repo, "rev-parse", "HEAD")


class Mirror(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Pin the original immutable release as a fixture. New operator
        # selections and edited live listings must not change this scenario.
        private = tempfile.TemporaryDirectory()
        cls.addClassCleanup(private.cleanup)
        cls.seed = Path(private.name).resolve()
        data = cls.seed / "catalog"
        folder = data / "kiln"
        source = release.ROOT / "kiln"
        cls.addClassCleanup(setattr, release, "HGS", release.HGS)
        release.HGS = os.environ.get("HGS_TEST_BIN") or shutil.which("hgs")
        first = Path("releases/1.0.0")
        shutil.copytree(source / first, folder / first)
        report = official.document(folder / first / "review.json")
        (folder / "manifests").mkdir()
        for path in release.sources(source, report["packages"] + report["withdrawn"]):
            shutil.copyfile(path, folder / "manifests" / path.name)
        (folder / "listings").mkdir()
        for row in report["packages"]:
            card = {"schema": 1, "id": row["id"], "version": row["version"], "defaultLocale": "en",
                    "locales": {"en": {"name": "Counter", "description": "Demo", "dataUse": "Counts"}},
                    "license": "MIT", "support": "https://example.test/support",
                    "history": [{"version": row["version"], "summary": "Added counters"}]}
            (folder / "listings" / (row["id"].partition(".")[2] + ".json")).write_bytes(official.encoded(card))
        bootstrap = official.document(sync.APP / sync.review.REGISTRY)["events"][0]
        (cls.seed / sync.review.REGISTRY).write_bytes(official.encoded({"schema": 1, "events": [bootstrap]}))
        lock = {"schema": 1, "sources": [official.candidate(data, "kiln")]}
        (cls.seed / sync.LOCK).write_bytes(official.encoded(lock))
        (cls.seed / "catalog.json").write_bytes(official.export(data))

    def setUp(self):
        private = tempfile.TemporaryDirectory()
        self.addCleanup(private.cleanup)
        root = Path(private.name).resolve()
        self.repo, self.app = root / "source", root / "app"
        self.data = self.repo / "catalog"
        shutil.copytree(self.seed, self.repo)
        self.snapshot = self.repo / "catalog.json"
        # A proposal outside the selection is never copied or executed.
        (self.data / "proposal").mkdir()
        (self.data / "proposal/release.py").write_text("raise SystemExit(1)")
        (self.data / "official.py").write_text("raise SystemExit(1)")
        git(self.repo, "init", "-q")
        self.base = commit(self.repo)
        shutil.copytree(self.data, self.app / "catalog", ignore=shutil.ignore_patterns("*.py", "proposal"))
        (self.app / sync.SNAPSHOT).parent.mkdir(parents=True)
        shutil.copyfile(self.snapshot, self.app / sync.SNAPSHOT)
        (self.app / sync.REVISION).write_bytes((self.base + "\n").encode())
        git(self.app, "init", "-q")
        commit(self.app)

    def run_sync(self, revision, *, check=False, ok=True, app=None):
        args = [str(self.repo), "--revision", revision, "--app", str(app or self.app)]
        if check:
            args.append("--check")
        output, error = io.StringIO(), io.StringIO()
        with patch.object(sync, "APP", self.app), contextlib.redirect_stdout(output), contextlib.redirect_stderr(error):
            rc = sync.main(args)
        self.assertEqual(rc, 0 if ok else 1, error.getvalue() or output.getvalue())
        if ok:
            self.assertEqual(json.loads(output.getvalue())["revision"], revision)
        return error.getvalue()

    def test_exact_snapshot_and_identical_non_operator_revision(self):
        self.run_sync(self.base, check=True)
        (self.repo / "README.md").write_text("No data changes")
        self.run_sync(self.base, check=True, ok=False)
        revision = commit(self.repo)
        self.run_sync(self.base, check=True, ok=False)
        self.run_sync(revision, check=True, ok=False)
        self.assertEqual(git(self.app, "status", "--porcelain"), "")
        self.run_sync(revision)
        self.assertEqual(git(self.app, "diff", "--name-only"), sync.REVISION)
        self.run_sync(revision, check=True)
        self.assertFalse((self.app / "catalog/proposal").exists())
        self.assertFalse((self.app / "catalog/official.py").exists())

    def test_new_release_removes_only_withdrawn_listing_and_keeps_history(self):
        folder = self.data / "kiln"
        release.create(folder, "1.0.1", ["batch-watch-1.1.0.json", "shift-handoff-1.0.0.json"],
                       ["batch-watch-1.0.0.json", "fleet-pulse-1.0.0.json"])
        (folder / "listings/fleet-pulse.json").unlink()
        lock = official.document(self.repo / sync.LOCK)
        lock["sources"] = [official.candidate(self.data, "kiln") if row["namespace"] == "kiln" else row
                           for row in lock["sources"]]
        (self.repo / sync.LOCK).write_bytes(official.encoded(lock))
        self.snapshot.write_bytes(official.export(self.data))
        revision = commit(self.repo)
        self.run_sync(revision)
        candidate = self.app / "catalog/kiln"
        self.assertFalse((candidate / "listings/fleet-pulse.json").exists())
        self.assertTrue((candidate / "manifests/fleet-pulse-1.0.0.json").is_file())
        self.assertTrue((candidate / "releases/1.0.1/review.json").is_file())
        self.run_sync(revision, check=True)

    def test_immutable_source_reformat_and_publisher_regression_are_held(self):
        path = self.data / "kiln/manifests/fleet-pulse-1.0.0.json"
        original = path.read_bytes()
        path.write_bytes(original + b" ")
        self.assertIn("immutable", self.run_sync(commit(self.repo), ok=False))
        path.write_bytes(original)
        registry = self.repo / sync.review.REGISTRY
        before = registry.read_bytes()
        doc = json.loads(before)
        doc["events"].append(dict(action="register", namespace="sample", actor="alex", subject="alex",
                                  subjectId=42, reviewers=["nora"], evidence="issue:4", reason="Pilot"))
        registry.write_bytes(official.encoded(doc))
        self.run_sync(commit(self.repo))
        commit(self.app)
        registry.write_bytes(before)
        self.assertIn("append-only", self.run_sync(commit(self.repo), ok=False))
        self.assertEqual(git(self.app, "status", "--porcelain"), "")

    def test_oversize_mismatched_and_linked_data_never_modify_the_app(self):
        previous = self.snapshot.read_bytes()
        for content in (previous.rstrip(), b"x" * (official.MAX_BYTES + 1)):
            self.snapshot.write_bytes(content)
            self.run_sync(commit(self.repo), ok=False)
        self.snapshot.unlink()
        self.snapshot.symlink_to("catalog/official-sources.lock")
        self.run_sync(commit(self.repo), ok=False)
        self.assertEqual(git(self.app, "status", "--porcelain"), "")

    def test_proposed_app_tree_uses_protected_history_and_exact_mirror_only(self):
        candidate = self.app.parent / "candidate"
        shutil.copytree(self.app, candidate, ignore=shutil.ignore_patterns(".git"))
        (candidate / "catalog/official.py").write_text("raise SystemExit(1)")
        self.run_sync(self.base, check=True, app=candidate)
        (candidate / sync.REVISION).write_text(self.base)
        self.run_sync(self.base, check=True, ok=False, app=candidate)
        (candidate / sync.REVISION).write_bytes((self.base + "\n").encode())
        (candidate / "catalog/kiln/listings/new.json").write_text("{}")
        self.run_sync(self.base, check=True, ok=False, app=candidate)
        (candidate / "catalog/kiln/listings/new.json").unlink()
        (candidate / "catalog/unselected").mkdir()
        self.assertIn("unexpected namespace", self.run_sync(self.base, check=True, ok=False, app=candidate))
        (candidate / "catalog/unselected").rmdir()
        (candidate / "catalog/other.json").write_text("{}")
        self.assertIn("top-level", self.run_sync(self.base, check=True, ok=False, app=candidate))
        (candidate / "catalog/other.json").unlink()
        (self.app / sync.REVISION).write_bytes(("a" * 40 + "\n").encode())
        self.run_sync(self.base, check=True, ok=False, app=candidate)


if __name__ == "__main__":
    unittest.main()
