"""Rehearse submission and re-review against isolated Git objects, offline."""

import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import github_review as github
import release
import review


class Submission(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Test",
             "-c", "user.email=test.invalid", "-c", "commit.gpgSign=false", *args],
            cwd=self.root, text=True,
        ).strip()

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "Synthetic submission")
        return self.git("rev-parse", "HEAD")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.git("init", "--quiet")
        self.catalog = self.root / "catalog"
        self.catalog.mkdir()
        self.registry = self.catalog / "publishers.json"
        shutil.copyfile(release.ROOT / self.registry.name, self.registry)
        self.bootstrap = self.commit()
        self.event = {"action": "register", "namespace": "trestle", "actor": "alex",
                      "subject": "alex", "subjectId": 10, "reviewers": ["nora"],
                      "evidence": "issue:42", "reason": "Verified control and contact"}
        self.append(self.event)
        self.base = self.commit()

    def append(self, event):
        registry = review.document(self.registry)
        registry["events"].append(event)
        self.registry.write_text(json.dumps(registry))

    def submit(self, version="1.0.0"):
        folder = self.catalog / "trestle"
        manifests, cards = folder / "manifests", folder / "listings"
        for area in (manifests, cards):
            area.mkdir(exist_ok=True, parents=True)
        package = review.document(release.ROOT / "kiln/manifests/fleet-pulse-1.0.0.json")
        package.update(id="trestle.desk", version=version)
        if version == "1.0.0":
            package["contributes"].pop()
            package["permissions"].pop()
            package["requires"]["features"].pop()
        filename = f"desk-{version}.json"
        (manifests / filename).write_text(json.dumps(package))
        release.create(folder, version, [filename], [])
        card = review.document(release.ROOT / "kiln/listings/fleet-pulse.json")
        card.update(id=package["id"], version=version)
        card["history"][0]["version"] = version
        (cards / "desk.json").write_text(json.dumps(card))
        return folder

    def test_registration_needs_independent_evidence_and_cannot_include_a_release(self):
        args = self.root, self.bootstrap, self.base, "alex", 10
        self.assertEqual(review.review(*args)["status"], "needs_review")
        for voters, owner in [({}, 10), ({"nora": 10}, 10), ({"nora": 11}, 20)]:
            with self.assertRaises(ValueError):
                review.review(*args, voters, lambda _: owner)
        result = review.review(*args, {"nora": 11}, lambda _: 10)
        self.assertEqual(result["status"], "reviewed")
        self.submit()
        with self.assertRaisesRegex(ValueError, "separate"):
            review.review(self.root, self.bootstrap, self.commit(), "alex", 10)

    def test_publisher_authority_does_not_cover_official_selection(self):
        (self.catalog / "official-sources.lock").write_text('{"schema":1,"sources":[]}')
        with self.assertRaisesRegex(ValueError, "one namespace"):
            review.review(self.root, self.base, self.commit(), "alex", 10)
        self.submit()
        with self.assertRaisesRegex(ValueError, "one namespace"):
            review.review(self.root, self.base, self.commit(), "alex", 10)

    def test_publication_requires_a_current_active_account_and_independent_approval(self):
        self.submit()
        head = self.commit()
        for author, uid, voters in [
                ("alex", 20, None), ("outsider", 10, None), ("alex", 10, {}),
                ("alex", 10, {"other": 10}), ("alex", 10, {"alex": 10})]:
            with self.assertRaises(ValueError):
                review.review(self.root, self.base, head, author, uid, voters)
        checked = review.review(self.root, self.base, head, "alex", 10, {"nora": 11})
        self.assertEqual(checked["head"], head)
        self.assertEqual(checked["permissionChanges"]["trestle.desk"]["added"],
                         ["overview.active.read/1"])
        with self.assertRaisesRegex(ValueError, "commit"):
            review.review(self.root, self.base, self.git("rev-parse", "HEAD^{tree}"), "alex", 10)

    def test_update_compares_permissions_and_protects_history(self):
        folder = self.submit()
        base = self.commit()
        self.submit("1.1.0")
        head = self.commit()
        self.assertEqual(review.review(self.root, base, head, "alex", 10)["permissionChanges"],
                         {"trestle.desk": {"added": ["overview.all.read/1"], "removed": []}})
        shutil.rmtree(folder / "releases/1.0.0")
        (folder / "manifests/desk-1.0.0.json").unlink()
        # The remaining version still reproduces in isolation.
        release.verify(folder)
        with self.assertRaisesRegex(ValueError, "immutable"):
            review.review(self.root, base, self.commit(), "alex", 10)

    def test_acknowledgment_rechecks_public_evidence_and_recipient(self):
        def verify(reference, ids):
            def response(path, _):
                if path.endswith("/commits/main"):
                    return {"sha": self.bootstrap}
                if path.endswith("/pulls/7"):
                    return dict(head=self.base, base=self.bootstrap, state="open", draft=False,
                                author="Alex", id=10, holds=[], repo=github.REPO, target="main")
                if "/reviews?" in path:
                    return [dict(id=45, uid=11, login="Nora", state="APPROVED",
                                 commit_id=self.base, explained=True)]
                if path.endswith("/permission"):
                    return dict(id=11, login="Nora", permission="write")
                if path == "users/alex":
                    return {"login": "alex", "id": ids.pop(0)}
                if path.endswith("/issues/42"):
                    return reference
                self.fail(path)
            with patch.object(github, "api", response):
                return github.check(self.root, self.bootstrap, 7, review.review)
        reference = {"number": 42, "isPR": False}
        self.assertEqual(verify(reference, [10, 10])["reviews"], {"nora": 45})
        with self.assertRaisesRegex(ValueError, "evidence"):
            verify({**reference, "isPR": True}, [10])
        with self.assertRaisesRegex(ValueError, "recipient"):
            verify(reference, [10, 12])

    def test_older_insertion_into_the_release_history_is_blocked(self):
        folder = self.submit("1.1.0")
        base = self.commit()
        (folder / "releases/1.0.0").mkdir()
        (folder / "releases/1.0.0/review.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "above"):
            review.review(self.root, base, self.commit(), "alex", 10)

    def test_withdraw_removed_offers(self):
        folder = self.submit()
        base = self.commit()
        other = review.document(folder / "manifests/desk-1.0.0.json")
        other["id"] = "trestle.other"
        (folder / "manifests/other-1.0.0.json").write_text(json.dumps(other))
        release.create(folder, "1.1.0", [], ["other-1.0.0.json"])
        (folder / "listings/desk.json").unlink()
        with self.assertRaisesRegex(ValueError, "withdraw"):
            review.review(self.root, base, self.commit(), "alex", 10)

    def test_invalid_cards_mixed_code_and_links_never_pass(self):
        folder = self.submit()
        card = folder / "listings/desk.json"
        original = card.read_bytes()
        for data in [original.replace(b'1.0.0', b'2.0.0'), b'{"a":1,"a":2}', b' ' * 17000]:
            card.write_bytes(data)
            with self.assertRaises(ValueError):
                review.review(self.root, self.base, self.commit(), "alex", 10)
        card.write_bytes(original)
        (self.catalog / "release.py").write_text('raise RuntimeError("untrusted")')
        with self.assertRaisesRegex(ValueError, "separate"):
            review.review(self.root, self.base, self.commit(), "alex", 10)
        (self.catalog / "release.py").unlink()
        card.unlink()
        card.symlink_to(self.registry)
        with self.assertRaisesRegex(ValueError, "nonexecutable"):
            review.review(self.root, self.base, self.commit(), "alex", 10)

    def test_non_active_grants_and_departures_are_checked_against_the_base(self):
        self.append({**self.event, "action": "grant", "subject": "sam", "subjectId": 15})
        self.append({**self.event, "action": "revoke", "subject": "sam", "subjectId": 15})
        base = self.commit()
        self.submit()
        head = self.commit()
        with self.assertRaisesRegex(ValueError, "active"):
            review.review(self.root, base, head, "sam", 15)
        self.append({**self.event, "action": "freeze"})
        base = self.commit()
        self.submit("1.1.0")
        with self.assertRaisesRegex(ValueError, "active"):
            review.review(self.root, base, self.commit(), "alex", 10)


class GithubChecks(unittest.TestCase):
    def setUp(self):
        self.pr = dict(head="b"*40, base="a"*40, state="open", draft=False,
                       author="Alex", id=10, holds=[], repo=github.REPO, target="main")
        self.approve = dict(id=45, uid=11, login="Nora", state="APPROVED",
                            commit_id=self.pr["head"], explained=True)
        self.rows = [self.approve]
        self.role = dict(id=11, login="Nora", permission="write")

    def response(self, path, _):
        if path.endswith("/commits/main"):
            return {"sha": "a"*40}
        if "/reviews?" in path:
            return self.rows
        if path.endswith("/permission"):
            return self.role.copy()
        if path.endswith("/pulls/7"):
            return self.pr.copy()
        self.fail(path)

    def run_check(self, change=None):
        def review_stub(repo, base, head, actor, number, approvals, resolve):
            self.assertEqual((actor, number), ("alex", 10))
            if not approvals:
                raise ValueError("no independent approvals")
            if change:
                change()
            return {"approvals": approvals}
        with patch.object(github, "api", self.response):
            return github.check(Path("."), "a"*40, 7, review_stub)

    def test_approval_on_the_latest_revision_with_an_explanation(self):
        self.rows.append({**self.approve, "state": "COMMENTED"})
        self.assertEqual(self.run_check()["reviews"], {"nora": 45})
        for patch_row in [{"commit_id": "c"*40}, {"state": "DISMISSED"}, {"explained": False},
                          {"state": "CHANGES_REQUESTED"}, {"login": None}]:
            self.rows = [self.approve, {**self.approve, **patch_row}]
            with self.assertRaises(ValueError):
                self.run_check()

    def test_return_correction_then_re_review(self):
        self.rows = [{**self.approve, "state": "CHANGES_REQUESTED"}]
        with self.assertRaisesRegex(ValueError, "resolve"):
            self.run_check()
        self.rows.append(self.approve)
        self.assertEqual(self.run_check()["reviews"], {"nora": 45})

    def test_hold_or_stale_review_fails_closed(self):
        with self.assertRaises(ValueError):
            self.run_check(lambda: self.pr.update(holds=["waiting-on-author"]))
        self.pr["holds"] = []
        with self.assertRaises(ValueError):
            self.run_check(lambda: self.pr.update(head="d"*40))

    def test_recheck_maintainer_access(self):
        with self.assertRaises(ValueError):
            self.run_check(lambda: self.role.update(permission="read"))
        self.role.update(permission="admin", id=12)
        with self.assertRaises(ValueError):
            self.run_check()


if __name__ == "__main__":
    unittest.main()
