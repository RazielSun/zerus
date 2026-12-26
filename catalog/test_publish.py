"""Rehearse release delivery with real Git history and fake GitHub and delivery calls."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import github_review as github
import publish
import release
import review


class Delivery(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Test",
             "-c", "user.email=test.invalid", "-c", "commit.gpgSign=false", *args],
            cwd=self.repo, text=True,
        ).strip()

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "Catalog data")
        return self.git("rev-parse", "HEAD")

    def merge(self, base):
        head = self.commit()
        self.git("checkout", "-q", "--detach", base)
        self.git("merge", "--no-ff", "-qm", "Merge proposal", head)
        self.main = self.git("rev-parse", "HEAD")
        self.pr.update(base=base, head=head, merge=self.main)
        self.vote.update(commit_id=head)
        self.args.head = head

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.repo = root / "checkout"
        self.catalog = self.repo / "catalog"
        self.catalog.mkdir(parents=True)
        self.registry = self.catalog / "publishers.json"
        shutil.copyfile(release.ROOT / self.registry.name, self.registry)
        self.git("init", "--quiet")
        base = self.commit()
        shutil.copytree(release.ROOT / "kiln", self.catalog / "kiln")
        self.catalog_bytes = (self.catalog / "kiln/releases/1.0.0/kiln.json").read_bytes()
        owner = review.document(self.registry)["events"][0]
        self.pr = dict(state="closed", merged=True, mergedAt="2026-01-03T00:00:00Z",
                       target="main", repo=github.REPO, author=owner["owner"],
                       id=owner["ownerId"], holds=[])
        self.vote = dict(id=45, uid=11, login="Nora", state="APPROVED", explained=True,
                         submitted_at="2026-01-02T00:00:00Z")
        self.role = dict(id=11, login="Nora", permission="write")
        now = int(time.time())
        self.args = SimpleNamespace(pr=7, namespace="kiln", version="1.0.0", key="a" * 64,
                                    sequence=12, issued_at=now - 10, expires_at=now + 600,
                                    expect_sha256=publish.digest(self.catalog_bytes),
                                    hgs=Path(sys.executable), signer=Path(sys.executable),
                                    evidence=root / "proof", publisher=None, directory=root / "out")
        self.args.directory.mkdir()
        self.merge(base)
        self.calls = []
        self.snapshots = 0
        self.failure = None
        self.override = {}
        for obj, func, fake in ((github, "api", self.api), (publish, "invoke", self.invoke)):
            intercept = patch.object(obj, func, side_effect=fake)
            intercept.start()
            self.addCleanup(intercept.stop)

    def api(self, path, _):
        if path == f"{github.API}/pulls/7":
            self.snapshots += 1
            return self.pr.copy()
        if path == f"{github.API}/pulls/7/reviews?per_page=100&page=1":
            return [self.vote.copy()]
        if path == f"{github.API}/collaborators/nora/permission":
            if self.failure == f"role-{self.snapshots}":
                return {**self.role, "permission": "read"}
            return self.role.copy()
        if path == f"{github.API}/commits/main":
            return {"sha": self.main}
        self.fail(path)

    def invoke(self, hgs, action, *argv):
        args = self.args
        self.calls.append(action)
        self.assertEqual(hgs, args.hgs)
        if self.failure == action:
            raise subprocess.TimeoutExpired(action, 60)
        proof = args.evidence
        signed = proof / "signed.json"
        edition = dict(sequence=args.sequence, issuedAt=args.issued_at, expiresAt=args.expires_at)
        if action == "sign":
            self.assertEqual(argv, (proof / "catalog.json", "--namespace", "kiln", "--key", args.key,
                                    "--sequence", "12", "--issued-at", str(args.issued_at),
                                    "--expires-at", str(args.expires_at), "--expect-sha256",
                                    args.expect_sha256, "--signer", args.signer))
            self.assertEqual(argv[0].read_bytes(), self.catalog_bytes)
            self.assertEqual(review.document(proof / "reviewed.json")["head"], self.pr["head"])
            result = dict(schema=2, catalog=json.loads(self.catalog_bytes), **edition)
        elif action == "catalog":
            self.assertEqual(argv, ("verify-target", signed, "kiln", args.key))
            result = dict(namespace="kiln", publisherKey=args.key, **edition)
        elif action == "publish":
            target = [args.directory] if args.directory else ["--publisher", args.publisher]
            pin = publish.digest(signed.read_bytes())
            self.assertEqual(argv, (signed, *target, "--namespace", "kiln", "--key", args.key,
                                    "--expect-sha256", pin))
            self.assertEqual(review.document(proof / "publishing.json")["signedSha256"], pin)
            result = dict(apiVersion=1, namespace="kiln", sequence=12, sha256=pin)
            if args.directory:
                result.update(created=True, filename="kiln-12.json")
            else:
                result.update(acknowledged=True)
        else:
            self.fail(action)
        result.update(self.override.get(action, {}))
        return json.dumps(result, separators=(",", ":")).encode() + b"\n"

    def reject(self, reason=None):
        with self.assertRaisesRegex(ValueError, reason or ".+"):
            publish.run(self.repo, self.args)
        self.assertEqual(self.calls, [])

    def test_records_both_hashes_approvals_and_exact_commits_once(self):
        (self.repo / "unrelated").write_text("later change")
        self.main = self.commit()
        result = publish.run(self.repo, self.args)
        self.assertEqual(self.calls, ["sign", "catalog", "publish"])
        self.assertEqual(self.snapshots, 3)
        self.assertEqual(result["status"], "published")
        self.assertEqual(result["approvals"], {"nora": 11})
        self.assertEqual(result["reviews"], {"nora": 45})
        self.assertEqual(result["reviewedAt"], {"nora": self.vote["submitted_at"]})
        self.assertEqual(result["main"], self.main)
        for key in ("head", "base", "merge"):
            self.assertEqual(result[key], self.pr[key])
        self.assertEqual(result["catalogSha256"], publish.digest(self.catalog_bytes))
        self.assertEqual(result["signedSha256"], result["receipt"]["sha256"])
        self.assertEqual(result, review.document(self.args.evidence / "published.json"))
        with self.assertRaisesRegex(ValueError, "fresh"):
            publish.run(self.repo, self.args)
        self.assertEqual(self.calls.count("sign"), 1)

    def qualify(self):
        import test_qualification
        record = test_qualification.sample()
        record.update(main=self.main, catalogSha256=self.args.expect_sha256,
                      publisherKey=self.args.key, sequence=self.args.sequence,
                      issuedAt=self.args.issued_at, expiresAt=self.args.expires_at)
        path = self.args.evidence.parent.resolve() / "review.json"
        self.args.public_qualification = path
        self.args.expect_qualification_sha256 = test_qualification.bundle(path, record)
        return path

    def test_public_release_pins_pilot_evidence(self):
        self.qualify()
        outcome = publish.run(self.repo, self.args)
        self.assertEqual(outcome["qualificationSha256"], self.args.expect_qualification_sha256)

    def test_artifact_missing_before_signing_leaves_no_reservation(self):
        path = self.qualify()
        pin = review.document(path)["evidence"]["independentReviewer"]
        (path.parent / "artifacts" / pin).unlink()
        with self.assertRaisesRegex(ValueError, "independentReviewer"):
            publish.run(self.repo, self.args)
        self.assertFalse(self.args.evidence.exists())
        self.assertEqual(self.calls, [])

    def test_artifact_changed_after_intent_withholds_delivery(self):
        path = self.qualify()
        pin = review.document(path)["trials"]["partition"]["evidence"]
        original = publish.store

        def mutate(target, content):
            original(target, content)
            if target.name == "publishing.json":
                (path.parent / "artifacts" / pin).write_bytes(b"edited")

        with patch.object(publish, "store", mutate), patch.object(publish, "send") as send:
            with self.assertRaisesRegex(ValueError, "partition.evidence"):
                publish.run(self.repo, self.args)
            send.assert_not_called()
        self.assertTrue((self.args.evidence / "signed.json").exists())

    def test_qualification_lost_after_signing_withholds_delivery(self):
        path = self.qualify()
        original = publish.verify_signed
        def withdraw(*args):
            original(*args)
            path.write_text("{}")
        with patch.object(publish, "verify_signed", withdraw):
            with self.assertRaisesRegex(ValueError, "held"):
                publish.run(self.repo, self.args)
        self.assertEqual(self.calls, ["sign", "catalog"])
        self.assertFalse((self.args.evidence / "publishing.json").exists())

    def test_approval_lost_while_syncing_intent_withholds_delivery(self):
        path = self.qualify()
        original = publish.store

        def withdraw(target, content):
            original(target, content)
            if target.name == "publishing.json":
                path.write_text("{}")

        with patch.object(publish, "store", withdraw), patch.object(publish, "send") as send:
            with self.assertRaisesRegex(ValueError, "held"):
                publish.run(self.repo, self.args)
            send.assert_not_called()

    def test_uploader(self):
        self.args.directory = None
        self.args.publisher = Path(sys.executable)
        self.assertTrue(publish.run(self.repo, self.args)["receipt"]["acknowledged"])

    def test_no_late_or_withdrawn_approval_or_untrusted_head(self):
        for target, key, wrong in [
                (self.pr, "holds", ["deferred"]), (self.pr, "merged", False),
                (self.pr, "head", self.pr["base"]), (self.pr, "base", self.pr["head"]),
                (self.pr, "merge", self.pr["head"]), (self.role, "permission", "read"),
                (self.vote, "uid", 12), (self.vote, "explained", False),
                (self.vote, "state", "DISMISSED"), (self.vote, "state", "CHANGES_REQUESTED"),
                (self.vote, "commit_id", self.main), (self.vote, "submitted_at", self.pr["mergedAt"]),
                (self.vote, "submitted_at", "2026-01-04T00:00:00Z")]:
            with self.subTest(key=key, wrong=wrong), patch.dict(target, {key: wrong}):
                self.reject()
        (self.repo / "untracked").touch()
        self.reject("clean checkout")

    def test_rejects_mismatched_selection(self):
        for key, wrong in [("expect_sha256", publish.digest(self.catalog_bytes.rstrip())),
                           ("version", "1.1.0"), ("namespace", "other")]:
            with self.subTest(key=key), patch.object(self.args, key, wrong):
                self.reject("does not match")

    def test_rejects_merge_with_edits(self):
        (self.repo / "unexpected").touch()
        self.git("add", "-A")
        self.git("commit", "-q", "--amend", "--no-edit")
        self.main = self.pr["merge"] = self.git("rev-parse", "HEAD")
        self.reject("reviewed tree")

    def test_listing_edit_cannot_reissue_previous_catalog(self):
        card = self.catalog / "kiln/listings/batch-watch.json"
        card.write_text(card.read_text().replace("Batch Watch", "Batch Monitor"))
        self.merge(self.main)
        self.reject("introduce")

    def test_publisher_change_cannot_issue_a_catalog(self):
        registry = review.document(self.registry)
        registry["events"].append(dict(namespace="kiln", action="freeze", actor=self.pr["author"],
                                       subject=self.pr["author"], subjectId=self.pr["id"],
                                       evidence="pr:42", reviewers=["nora"], reason="Test"))
        self.registry.write_text(json.dumps(registry))
        self.merge(self.main)
        self.reject("does not match")

    def test_ownership_change_invalidates_review(self):
        registry = review.document(self.registry)
        registry["events"].append(dict(namespace="kiln", action="transfer", actor=self.pr["author"],
                                       subject="blair", subjectId=42, evidence="pr:42",
                                       reviewers=["nora", "sam"], reason="Transfer"))
        self.registry.write_text(json.dumps(registry))
        self.main = self.commit()
        self.reject("authority")

    def test_rejects_newer_release_and_registry_changes_even_after_reinstatement(self):
        later = self.catalog / "kiln/releases/1.1.0"
        shutil.copytree(later.parent / "1.0.0", later)
        self.main = self.commit()
        self.reject("namespace changed")
        shutil.rmtree(later)
        registry = review.document(self.registry)
        for action in ("freeze", "reinstate"):
            registry["events"].append(dict(namespace="kiln", action=action, actor=self.pr["author"],
                                           subject=self.pr["author"], subjectId=self.pr["id"],
                                           evidence="pr:42", reviewers=["nora"], reason="Test"))
            self.registry.write_text(json.dumps(registry))
            self.main = self.commit()
            self.reject("authority")

    def test_rechecks_just_before_signing(self):
        self.failure = "role-2"
        self.reject("before signing")

    def test_rechecks_just_before_publication(self):
        self.failure = "role-3"
        with self.assertRaisesRegex(ValueError, "withheld"):
            publish.run(self.repo, self.args)
        self.assertEqual(self.calls, ["sign", "catalog"])
        self.assertTrue((self.args.evidence / "signed-proof.json").is_file())

    def test_signing_timeout_is_not_retried(self):
        self.failure = "sign"
        with self.assertRaises(publish.Unknown):
            publish.run(self.repo, self.args)
        self.assertEqual(self.calls, ["sign"])
        self.assertTrue((self.args.evidence / "reviewed.json").is_file())

    def test_substituted_catalog_never_reaches_publisher(self):
        self.override["sign"] = {"catalog": {}}
        with self.assertRaises(publish.Unknown):
            publish.run(self.repo, self.args)
        self.assertEqual(self.calls, ["sign", "catalog"])

    def test_unconfirmed_publication_preserves_both_files_and_intent(self):
        for failure in ("publish", "receipt"):
            with self.subTest(failure=failure):
                self.args.evidence = self.args.evidence.parent / failure
                self.calls.clear()
                self.failure = failure
                self.override["publish"] = {"sha256": "0" * 64}
                with self.assertRaises(publish.Unknown):
                    publish.run(self.repo, self.args)
                self.assertEqual(self.calls, ["sign", "catalog", "publish"])
                proof = self.args.evidence
                intent = review.document(proof / "publishing.json")
                self.assertEqual(intent["signedSha256"], publish.digest((proof / "signed.json").read_bytes()))
                self.assertEqual(intent["catalogSha256"], self.args.expect_sha256)
                self.assertFalse((proof / "published.json").exists())


if __name__ == "__main__":
    unittest.main()
