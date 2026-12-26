"""Cross-edition and cross-publisher checks for the paged catalog."""

from copy import deepcopy
import hashlib
import unittest

if __package__:
    from . import history
else:
    import history


def pin(label):
    return hashlib.sha256(label.encode()).hexdigest()


def publisher(name, sequence=1, status="active"):
    return {"namespace": name, "key": pin(name), "sequence": sequence,
            "sha256": pin(f"{name}-{sequence}"), "expiresAt": 2000000000, "status": status}


def package(name="ember.watch", version="1.0.0"):
    return {"id": name, "version": version, "digest": pin(name + version)}


def snapshot(prior, publishers, offers, notices):
    bans, events = history.advance(prior, publishers, offers, notices)
    result = {"publishers": publishers, "offers": offers, "withdrawals": bans, "history": events}
    history.validate(result)
    return result


class History(unittest.TestCase):
    def setUp(self):
        self.old = package()
        self.live = {**package(version="2.0.0"), "title": "Watch"}
        self.first = snapshot(None, [publisher("ember")], [self.live], [self.old])

    def test_two_independent_publishers_across_page_boundaries(self):
        publishers = [publisher("ember", 8), publisher("kiln", 2)]
        offers, notices = [], []
        for namespace, count in (("ember", 9), ("kiln", 8)):
            offers.extend(package(f"{namespace}.job{i}", "3.0.0") for i in range(count))
            notices.extend(package(f"{namespace}.old{i}") for i in range(count + 8))
        first = snapshot(None, publishers, offers, notices)
        self.assertEqual(len(first["offers"]), 17)
        self.assertEqual(len(first["withdrawals"]), 33)
        self.assertEqual(first, snapshot(None, publishers, offers, notices[::-1]))
        original = deepcopy(first)
        new_notice = package("ember.early")
        # No Kiln publication and the new Ember catalog omits its old notices.
        next_publishers = [publisher("ember", 9), publishers[1]]
        second = snapshot(first, next_publishers, offers, notices[17:] + [new_notice])
        self.assertEqual(first, original)
        self.assertEqual(second["withdrawals"][0], new_notice)
        self.assertEqual(second["history"], first["history"] + [{**new_notice, "sequence": 9}])
        self.assertEqual([row["sequence"] for row in second["history"][:33]], [8] * 17 + [2] * 16)
        self.assertEqual(second, snapshot(second, next_publishers, offers, [new_notice]))
        second["history"][0]["sequence"] = 1
        second["withdrawals"][1]["digest"] = "0" * 64
        self.assertEqual(first, original)

    def test_semantic_order_floor_and_correction(self):
        versions = ["1.10.0", "1.2.0"]
        notices = [package(version=v) for v in versions]
        first = snapshot(None, [publisher("ember")], [], notices)
        self.assertEqual([r["version"] for r in first["withdrawals"]], versions[::-1])
        for number in ("1.10.0", "1.9.9", "0.9.1"):
            with self.assertRaisesRegex(ValueError, "withdrawn"):
                history.advance(first, [publisher("ember", 2)], [package(version=number)], [])
        corrected = snapshot(first, [publisher("ember", 2)], [package(version="1.10.1")], [])
        self.assertEqual(corrected["history"], first["history"])

    def test_exact_removed_offer_and_rollbacks(self):
        publishers = [publisher("ember", 3)]
        for offers, notices in (
            ([], []), ([], [package(version="3.0.0")]),
            ([], [package("ember.other", "2.0.0")]),
            ([package(version="1.10.0")], []),
            ([{**self.live, "digest": pin("other")}], []),
            ([self.live], [{**self.old, "digest": pin("other")}]),
            ([{**self.live, "version": "2.0.1"}], []),
            ([], [{**package(version="2.0.0"), "digest": pin("other")}]),
        ):
            with self.subTest(offers=offers, notices=notices), self.assertRaises(ValueError):
                history.advance(self.first, publishers, offers, notices)
        second = snapshot(self.first, publishers, [], [package(version="2.0.0")])
        self.assertEqual(len(second["history"]), 2)
        with self.assertRaises(ValueError):
            history.advance(second, [publisher("ember", 4)], [self.live], [])
        snapshot(second, [publisher("ember", 4)], [package(version="2.0.1")], [])

    def test_independent_namespaces_and_publisher_pins(self):
        ember = publisher("ember", 3)
        publishers = [ember, publisher("kiln")]
        unrelated = {**package("kiln.other"), "digest": self.live["digest"]}
        prior = snapshot(None, publishers, [self.live], [unrelated])
        for replacement in [
            [publisher("kiln")], [ember], [publisher("ember", 1), publishers[1]],
            [{**ember, "key": pin("new")}, publishers[1]],
            [{**ember, "expiresAt": 123}, publishers[1]],
            [{**ember, "sha256": pin("fork")}, publishers[1]],
            [{**ember, "sequence": 4}, publishers[1]],
        ]:
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                history.advance(prior, replacement, [self.live], [])
        with self.assertRaises(ValueError):
            history.advance(prior, publishers, [self.live, package("kiln.fresh")], [])
        with self.assertRaises(ValueError):
            history.advance(prior, publishers, [self.live], [self.old])

    def test_support_end_and_freeze_are_distinct_from_withdrawal(self):
        frozen = snapshot(self.first, [publisher("ember", status="frozen")], [self.live], [])
        self.assertEqual(self.first, snapshot(frozen, self.first["publishers"], [self.live], []))
        retired = snapshot(frozen, [publisher("ember", status="retired")], [self.live], [])
        self.assertEqual(retired["withdrawals"], [self.old])
        self.assertEqual(retired["history"], self.first["history"])
        for status in ("active", "frozen"):
            with self.assertRaises(ValueError):
                history.advance(retired, [publisher("ember", status=status)], [self.live], [])
        for status in ("retired", "frozen"):
            with self.assertRaises(ValueError):
                history.advance(None, [publisher("ember", status=status)], [self.live], [])
            with self.assertRaises(ValueError):
                history.advance(frozen, [publisher("ember", 2, status)], [self.live], [])

    def test_prior_snapshot_inconsistency_blocks_future_writes(self):
        row = self.first["history"][0]
        for patch in [
            {"history": []}, {"withdrawals": []}, {"history": [row, row]},
            {"history": [{**row, "sequence": 2}]}, {"history": [{**row, "sequence": True}]},
            {"history": [{**row, "digest": pin("different")}]},
            {"withdrawals": [{**self.old, "sequence": 1}]}, {"offers": [self.old]},
        ]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                history.advance({**self.first, **patch}, [publisher("ember", 2)], [self.live], [])
        two = snapshot(self.first, [publisher("ember", 2)], [self.live], [package("ember.aaa")])
        for field in ("withdrawals", "history"):
            with self.assertRaises(ValueError):
                history.validate({**two, field: two[field][::-1]})

    def test_invalid_shapes_and_duplicate_rows(self):
        current = publisher("ember")
        for patch in [
            {"sequence": True}, {"sequence": 1.0}, {"sequence": 0}, {"sequence": 2**32},
            {"key": "A" * 64}, {"sha256": "a" * 63}, {"key": []},
            {"namespace": "a.b"}, {"namespace": "zerus"}, {"status": []}, {"extra": 1},
            {"expiresAt": 0}, {"expiresAt": 253402300800}, {"expiresAt": True},
        ]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                history.advance(None, [{**current, **patch}], [], [])
        for patch in [
            {"id": "ember"}, {"id": "ember.bad-"}, {"id": "ember." + "a" * 41},
            {"id": "ember..test"}, {"id": "kiln.foreign"}, {"id": "ember.Test"},
            {"id": []}, {"digest": {}}, {"digest": "A" * 64}, {"version": None},
            {"version": "1.02.0"}, {"version": "1.0.4294967296"},
        ]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                history.advance(None, [current], [{**self.old, **patch}], [])
        for publishers, offers, notices in [
            (None, [], []), ([current], None, []), ([current], [], {}), ([current, current], [], []),
            ([current], [self.old, self.live], []), ([current], [], [self.old, self.old]),
            ([current], [], [self.live]), ([current], [self.old], [self.old]),
        ]:
            with self.assertRaises(ValueError):
                history.advance(None, publishers, offers, notices)

    def test_total_limit_preserves_the_full_history(self):
        owners = [publisher(f"team{i}") for i in range(64)]
        with self.assertRaisesRegex(ValueError, "publisher count"):
            history.advance(None, owners + [publisher("overflow")], [], [])
        for field in ("offers", "withdrawals", "history"):
            with self.assertRaisesRegex(ValueError, "count"):
                history.validate({**self.first, field: [None] * 8193})
        bans = [package(version=f"1.0.{i}") for i in range(8192)]
        prior = {"publishers": [publisher("ember", 256)], "offers": [], "withdrawals": bans,
                 "history": [{**row, "sequence": i // 32 + 1} for i, row in enumerate(bans)]}
        history.validate(prior)
        with self.assertRaisesRegex(ValueError, "history limit"):
            history.advance(prior, [publisher("ember", 257)], [], [package(version="2.0.0")])
        self.assertEqual(len(prior["history"]), 8192)


if __name__ == "__main__":
    unittest.main()
