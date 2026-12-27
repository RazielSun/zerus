"""Use the real proposal CLI and an isolated data repository, without a remote."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import submit
import publishers


HGS = os.environ.get("HGS_TEST_BIN") or shutil.which("hgs")


@unittest.skipUnless(HGS, "set HGS_TEST_BIN to an hgs with extension submit")
class Submission(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Test",
             "-c", "user.email=test.invalid", "-c", "commit.gpgSign=false", *args],
            cwd=self.repo, text=True).strip()

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "Synthetic catalog")

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = self.root / "source"
        self.catalog = self.repo / "catalog"
        self.catalog.mkdir(parents=True)
        self.folder = self.catalog / "ember"
        self.git("init", "--quiet")
        self.events = [publishers._BOOTSTRAP, {
            "action": "register", "namespace": "ember", "actor": "alex", "subject": "alex",
            "subjectId": 10, "reviewers": ["nora"], "evidence": "issue:1", "reason": "Synthetic grant",
        }]
        self.lock = self.catalog / "official-sources.lock"
        self.lock.write_text("unchanged operator selection")
        self.registry()
        self.commit()
        self.input = self.root / "proposal.json"
        self.listing = self.root / "listing.json"
        self.propose()
        self.addCleanup(setattr, submit.release, "HGS", submit.release.HGS)
        submit.release.HGS = HGS

    def registry(self):
        (self.catalog / "publishers.json").write_text(json.dumps({"schema": 1, "events": self.events}))

    def cli(self, *args):
        return json.loads(subprocess.check_output([HGS, "extension", *args], cwd=self.root, timeout=30))

    def card(self, key, version):
        return {"schema": 1, "id": key, "version": version, "defaultLocale": "en",
                "locales": {"en": {"name": "Workbench", "description": "A test counter",
                                    "dataUse": "Session counts"}},
                "license": "MIT", "support": "https://example.test/support",
                "history": [{"version": version, "summary": "Added counters"}]}

    def propose(self, version="1.0.0", previous=None):
        key = "ember.team.watch"
        manifest = self.cli("create", key)
        manifest["version"] = version
        fresh = self.root / "draft.json"
        fresh.write_text(json.dumps(manifest))
        flags = ["--previous", previous] if previous else []
        self.proposal = self.cli("submit", fresh, *flags)
        self.input.write_text(json.dumps(self.proposal))
        self.listing.write_text(json.dumps(self.card(key, version)))

    def invoke(self, *args, ok=True, script=submit.__file__):
        result = subprocess.run(
            [sys.executable, "-B", script, self.input, self.listing, "--hgs", HGS, *args],
            cwd=self.repo, capture_output=True, timeout=60, text=True)
        self.assertEqual(result.returncode, 0 if ok else 1, result)
        self.assertFalse(result.stderr if ok else result.stdout)
        self.assertEqual(self.lock.read_text(), "unchanged operator selection")
        report = json.loads(result.stdout if ok else result.stderr)
        self.assertEqual(report["status"], "prepared" if ok else "blocked")
        return report

    def test_installed_layout_only_needs_trusted_tools_and_registry(self):
        tool = self.repo / "tools/submit.py"
        tool.parent.mkdir()
        shutil.copyfile(submit.__file__, tool)
        for module in (submit.official, submit.listing, submit.review, submit.release, publishers):
            shutil.copyfile(module.__file__, self.catalog / Path(module.__file__).name)
        self.commit()
        self.assertEqual(self.invoke(script=tool)["release"], "1.0.0")

    def test_first_release_then_update_keeps_other_offers_history_and_withdrawals(self):
        before = self.git("rev-parse", "HEAD")
        first = self.invoke("--actor", "Alex", "--actor-id", "10")
        self.assertEqual(first["release"], "1.0.0")
        self.assertEqual(first["owner"], "alex")
        self.assertEqual(first["digest"], self.proposal["review"]["preview"]["digest"])
        self.assertEqual(first["listingPath"], "catalog/ember/listings/team.watch.json")
        old = self.repo / first["manifestPath"]
        self.assertEqual(json.loads(old.read_bytes()), self.proposal["manifest"])
        self.assertEqual(self.git("rev-parse", "HEAD"), before)
        self.assertFalse(self.git("diff", "--cached", "--name-only"))
        for version in ("1.0.0", "1.1.0"):
            manifest = self.cli("create", "ember.other")
            manifest["version"] = version
            (self.folder / f"manifests/other-{version}.json").write_text(json.dumps(manifest))
        (self.folder / "listings/other.json").write_text(json.dumps(self.card("ember.other", "1.1.0")))
        submit.release.create(self.folder, "1.0.1", [old.name, "other-1.1.0.json"], ["other-1.0.0.json"])
        self.commit()
        history = {p: p.read_bytes() for p in self.folder.rglob("*.json")}
        self.propose("1.2.0", old)
        self.proposal["previous"]["digest"] = "e" * 64
        self.input.write_text(json.dumps(self.proposal))
        self.invoke(ok=False)
        self.assertFalse(self.git("status", "--porcelain"))
        self.propose("1.2.0", old)
        update = self.invoke()
        self.assertEqual(update["release"], "1.0.2")
        checked = submit.review.inspect_namespace(self.folder)
        self.assertEqual([p["id"] for p in checked["packages"]], ["ember.team.watch", "ember.other"])
        self.assertEqual([p["version"] for p in checked["withdrawn"]], ["1.0.0"])
        for path, data in history.items():
            if path != self.repo / update["listingPath"]:
                self.assertEqual(path.read_bytes(), data)

    def test_refuses_bad_envelopes_listing_and_forged_review_without_writes(self):
        for patch_data in ({"apiVersion": True}, {"extra": "value"}, {"manifestPath": "../bad"},
                           {"namespace": "kiln"}, {"review": {**self.proposal["review"], "apiVersion": True}},
                           {"previous": {"version": "0.9.0", "digest": "a" * 64}}):
            self.input.write_text(json.dumps({**self.proposal, **patch_data}))
            self.invoke(ok=False)
        self.proposal["review"]["preview"]["permissions"] = []
        self.input.write_text(json.dumps(self.proposal))
        self.invoke(ok=False)
        self.propose()
        self.listing.write_text(json.dumps(self.card("ember.unrelated", "1.0.0")))
        self.invoke(ok=False)
        self.assertFalse(self.folder.exists())
        self.assertFalse(self.git("status", "--porcelain"))

    def test_refuses_dirty_repository_inactive_namespace_and_wrong_actor(self):
        self.invoke("--actor", "alex", "--actor-id", "11", ok=False)
        self.invoke("--actor", "nora", "--actor-id", "10", ok=False)
        self.lock.write_text("local edits")
        self.assertRaises(ValueError, submit.clean, self.repo)
        self.lock.write_text("unchanged operator selection")
        event = self.events.pop()
        self.registry()
        self.commit()
        self.invoke(ok=False)
        self.events.extend([event, dict(event, action="freeze")])
        self.registry()
        self.commit()
        self.invoke(ok=False)
        self.assertFalse(self.folder.exists())

    def test_failed_submission_keeps_concurrent_destination_and_cleans_only_own_files(self):
        folder = self.root / "stage" / "ember"
        files, old, _ = submit.prepare(folder, self.proposal, self.listing.read_bytes())
        link = os.link

        def collide(source, dest):
            if dest.name == "review.json":
                dest.write_text("other writer")
            link(source, dest)

        with patch.object(os, "link", collide), self.assertRaises(FileExistsError):
            submit.materialize(self.catalog, folder, files, old)
        remaining = list(self.folder.rglob("*.json"))
        self.assertEqual(len(remaining), 1)
        self.assertEqual(remaining[0].read_text(), "other writer")

    def test_concurrent_listing_edit_keeps_both_versions_for_review(self):
        old = self.listing.read_bytes()
        staged = self.root / "replacement"
        staged.write_bytes(b"replacement")
        link = os.link

        def intervene(source, dest, **kwargs):
            if source == staged:
                dest.write_text("editor")
            return link(source, dest, **kwargs)

        with patch.object(os, "link", intervene), self.assertRaisesRegex(ValueError, "original preserved"):
            submit.replace_listing(self.listing, staged, old)
        self.assertEqual(self.listing.read_text(), "editor")
        preserved, = self.root.glob(".restore-listing-*/listing.json")
        self.assertEqual(preserved.read_bytes(), old)


if __name__ == "__main__":
    unittest.main()
