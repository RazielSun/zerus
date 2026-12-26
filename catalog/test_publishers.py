"""Publisher review and lifecycle with synthetic identities and no network."""

import copy
import json
from pathlib import Path
import unittest

import publishers


def decision(action="register", **fields):
    return {
        "action": action, "namespace": "ember", "actor": "alex", "subject": "alex",
        "subjectId": {"alex": 10, "jade": 11, "kim": 12}.get(fields.get("subject", "alex"), 13),
        "evidence": "issue:42", "reviewers": ["nora"],
        "reason": "Verified namespace and support contact", **fields,
    }


def append(base, *events):
    return {**base, "events": [*base["events"], *events]}


class PublisherReview(unittest.TestCase):
    def setUp(self):
        registry = json.loads(Path(__file__).with_name("publishers.json").read_bytes())
        self.seed = {**registry, "events": registry["events"][:1]}
        self.base = append(self.seed, decision())
        self.team = append(self.base, decision("grant", subject="jade"))

    def test_seed_and_namespace_scoped_grants(self):
        kiln = publishers.load(self.seed)["kiln"]
        self.assertEqual(kiln.accounts, {"ufna": 271578})
        self.assertTrue(kiln.can_publish("UFNA"))
        self.assertFalse(kiln.can_publish("jade"))
        publishers.transition(self.seed, self.base, "Alex", {"Nora"})
        publishers.transition(self.base, self.team, "alex", {"nora"})
        team = publishers.load(self.team)["ember"]
        self.assertEqual(team.owner, "alex")
        self.assertEqual(team.members, {"jade"})
        self.assertEqual(team.accounts, {"alex": 10, "jade": 11})
        self.assertTrue(team.can_publish("JaDe"))
        self.assertFalse(team.can_publish("ufna"))
        self.assertFalse(team.can_publish(None))
        self.assertFalse(team.can_publish("jaDe "))

    def test_account_ids_are_unambiguous_and_retained_through_role_changes(self):
        for value in (True, None, "10", 10.0, -1, 0, 2**53):
            with self.assertRaises(ValueError):
                publishers.load(append(self.seed, decision(subjectId=value)))
        for event in (decision("grant", subject="kim", subjectId=11),
                      decision("grant", subject="kim", subjectId=10),
                      decision("revoke", subject="jade", subjectId=99),
                      decision("freeze", subjectId=99), decision("retire", subjectId=99),
                      decision("transfer", subject="jade", subjectId=77, reviewers=["mia", "nora"]),
                      decision("transfer", subject="zoe", subjectId=10, reviewers=["mia", "nora"])):
            with self.subTest(event=event), self.assertRaises(ValueError):
                publishers.load(append(self.team, event))
        moved = append(self.team, decision("transfer", subject="jade", reviewers=["mia", "nora"]))
        self.assertEqual(publishers.load(moved)["ember"].accounts, {"jade": 11})
        frozen = append(self.team, decision("freeze"))
        with self.assertRaises(ValueError):
            publishers.load(append(frozen, decision("reinstate", subjectId=80)))

    def test_cannot_invent_a_bootstrap_or_edit_the_existing_one(self):
        for field in ("namespace", "owner", "ownerId", "source", "action", "key"):
            altered = copy.deepcopy(self.seed)
            altered["events"][0][field] = "someone"
            with self.assertRaises(ValueError):
                publishers.load(altered)
        forged = copy.deepcopy(self.seed)
        forged["events"][0]["ownerId"] = 271578.0
        with self.assertRaises(ValueError):
            publishers.load(forged)
        with self.assertRaises(ValueError):
            publishers.load(append(self.seed, self.seed["events"][0]))

    def test_schema_and_evidence_are_required(self):
        for bad in (None, {}, {"events": []}, {**self.base, "schema": True},
                    {**self.base, "schema": 1.0}, {**self.base, "extra": 1},
                    {**self.base, "events": {}}, append(self.seed, [])):
            with self.assertRaises(ValueError):
                publishers.load(bad)
        for field in decision():
            del_field = decision()
            del del_field[field]
            with self.assertRaises(ValueError):
                publishers.load(append(self.seed, del_field))
        for fields in ({"approval": True}, {"key": "other"}, {"action": []},
                       {"reason": ""}, {"reason": 0}, {"reason": " "}, {"reason": "a\nb"},
                       {"reason": "x" * 513}, {"reason": "ok\u202e"}, {"reason": "<a>"},
                       {"evidence": 1}, {"evidence": "pr:0"}, {"evidence": "issue:09"},
                       {"evidence": "https://example.org"}, {"reviewers": "nora"}):
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                publishers.load(append(self.seed, decision(**fields)))

    def test_ownership_collision_even_after_rebase(self):
        rival = decision(actor="kim", subject="kim")
        with self.assertRaises(ValueError):
            publishers.transition(self.base, append(self.seed, rival), "kim", {"nora"})
        with self.assertRaises(ValueError):
            publishers.transition(self.base, append(self.base, rival), "kim", {"nora"})
        with self.assertRaises(ValueError):
            publishers.load(append(self.seed, decision(subject="kim")))
        for name in ("review", "studio", "zerus", "kiln", "", "7abc", "Acme", "acme-",
                     "a" * 41, "a.b", "../a", "ɐ", None):
            with self.subTest(name=name), self.assertRaises(ValueError):
                publishers.load(append(self.seed, decision(namespace=name)))

    def test_history_includes_reasons_and_evidence(self):
        for changed in (decision(reason="Overwritten"), decision(evidence="pr:123"),
                        decision(reviewers=["mira"])):
            proposal = append(self.seed, changed, decision("grant", subject="jade"))
            with self.assertRaises(ValueError):
                publishers.transition(self.base, proposal, "alex", {"nora"})
        for candidate in (self.base, self.seed, append(self.team, decision("retire"))):
            with self.assertRaises(ValueError):
                publishers.transition(self.base, candidate, "alex", {"nora"})

    def test_proposal_preflight_cannot_substitute_for_approval(self):
        publishers.transition(self.seed, self.base, "alex", None)
        for reviewers in (set(), {"alex"}, {"other"}, {"nora", "NORA"}, ["nora"], {"nora", " "},
                          {"nora", "Kim"}):
            with self.assertRaises(ValueError):
                publishers.transition(self.seed, self.base, "alex", reviewers)
        for actor in ("other", None, "ALEX ", "a--b", "é", "x" * 40):
            with self.assertRaises(ValueError):
                publishers.transition(self.seed, self.base, actor, None)

    def test_reviewers_must_be_named_and_independent(self):
        for reviewers in ([], ["alex"], ["jade"], ["kim"], ["nora", "nora"], ["a", "A"],
                          ["Nora"], ["nora", "mia"], ["mia", {}]):
            event = decision("grant", subject="kim", reviewers=reviewers)
            with self.subTest(reviewers=reviewers), self.assertRaises(ValueError):
                publishers.transition(self.team, append(self.team, event), "alex", None)
        for handle in ("-kate", "kate-", "k--ate", "@kate", "KATE", "k.ate", "x" * 40):
            with self.assertRaises(ValueError):
                publishers.load(append(self.team, decision("grant", subject=handle)))

    def test_only_owner_can_manage_members_and_a_member_can_leave(self):
        for event in (decision("grant", actor="jade", subject="tom"), decision("grant"),
                      decision("grant", subject="jade"), decision("revoke", subject="tom"),
                      decision("revoke", subject="jade", actor="kim"), decision("revoke")):
            with self.assertRaises(ValueError):
                publishers.load(append(self.team, event))
        for actor in ("alex", "jade"):
            gone = append(self.team, decision("revoke", actor=actor, subject="jade"))
            publishers.transition(self.team, gone, actor, {"nora"})
            self.assertFalse(publishers.load(gone)["ember"].can_publish("jade"))
            self.assertTrue(publishers.load(gone)["ember"].can_publish("alex"))

    def test_freeze_dispute_and_reinstatement(self):
        with self.assertRaises(ValueError):
            publishers.load(append(self.team, decision("freeze", actor="kim")))
        dispute = decision("freeze", actor="kim", reviewers=["mia", "nora"])
        held = append(self.team, dispute)
        publishers.transition(self.team, held, "kim", {"mia", "nora"})
        frozen = publishers.load(held)["ember"]
        self.assertEqual(frozen.status, "frozen")
        self.assertFalse(frozen.can_publish("alex"))
        self.assertFalse(frozen.can_publish("jade"))
        for event in (decision("grant", subject="tom"), decision("retire"),
                      decision("reinstate", actor="kim"), dispute):
            with self.assertRaises(ValueError):
                publishers.load(append(held, event))
        revoked = append(held, decision("revoke", subject="jade"))
        resumed = append(revoked, decision("reinstate"))
        publishers.transition(revoked, resumed, "alex", {"nora"})
        active = publishers.load(resumed)["ember"]
        self.assertTrue(active.can_publish("alex"))
        self.assertFalse(active.can_publish("jade"))
        self.assertEqual(active.accounts, {"alex": 10})

    def test_transfer_requires_two_independent_approvals_and_resets_grants(self):
        def transfer(*reviews):
            return decision("transfer", subject="kim", reviewers=list(reviews), evidence="pr:53")

        for change in (transfer("mia"), transfer("alex", "mia"), transfer("jade", "mia"),
                       transfer("kim", "mia"), transfer("mia", "mia")):
            with self.assertRaises(ValueError):
                publishers.load(append(self.team, change))
        moved = append(self.team, transfer("mia", "nora"))
        with self.assertRaises(ValueError):
            publishers.transition(self.team, moved, "alex", {"nora", "tom"})
        publishers.transition(self.team, moved, "alex", {"mia", "nora"})
        new = publishers.load(moved)["ember"]
        self.assertTrue(new.can_publish("kim"))
        self.assertFalse(new.can_publish("alex"))
        self.assertFalse(new.can_publish("jade"))
        with self.assertRaises(ValueError):
            publishers.load(append(moved, decision("grant", subject="tom")))
        frozen = append(self.team, decision("freeze"), transfer("mia", "nora"))
        self.assertFalse(publishers.load(frozen)["ember"].can_publish("kim"))

    def test_retirement_keeps_the_name_reserved(self):
        retired = append(self.team, decision("retire"))
        publishers.transition(self.team, retired, "alex", {"nora"})
        old = publishers.load(retired)["ember"]
        self.assertFalse(old.can_publish("alex"))
        self.assertFalse(old.can_publish("jade"))
        for action in ("register", "grant", "reinstate", "retire", "freeze", "transfer"):
            with self.assertRaises(ValueError):
                publishers.load(append(retired, decision(action)))


if __name__ == "__main__":
    unittest.main()
