"""Synthetic release exercises. No test record is a pilot result."""

import json
from pathlib import Path
import tempfile
import time
import unittest

import qualification as q


def sample():
    record = q.template()
    record.update(main="b" * 40, catalogSha256="a" * 64, publisherKey="5" * 64, sequence=12,
                  decision="open", reviewedAt=int(time.time()) - 10,
                  approvalExpiresAt=int(time.time()) + 300, issuedAt=int(time.time()) - 10,
                  expiresAt=int(time.time()) + 600, responseMinutes=60)
    record["evidence"] = dict.fromkeys(q.CHECKS, "a" * 64)
    record["maxIncrease"] = dict.fromkeys(q.METRICS, 2)
    for name in q.TRIALS:
        record["trials"][name].update(
            physicalDevices=20 if name == "tens" else 100,
            disconnected=10 if name == "partition" else 0,
            evidence="f" * 64, baseline=dict.fromkeys(q.METRICS, 100),
            extensions=dict.fromkeys(q.METRICS, 101))
    return record


class Qualification(unittest.TestCase):
    def test_no_defaults_no_simulated_substitution(self):
        result = q.evaluate(q.template(), time.time())
        self.assertFalse(result["ready"])
        self.assertIn("ownerHold", result["holds"])
        data = sample()
        data["evidence"]["externalAuthor"] = None
        data["trials"]["hundred"]["physicalDevices"] = 2
        data["trials"]["partition"]["disconnected"] = 0
        data["trials"]["tens"]["extensions"]["inputP95Ms"] = 103
        data["trials"]["tens"]["baseline"]["errors"] = True
        data["maxIncrease"]["peakMemoryBytes"] = float("nan")
        self.assertEqual(set(q.evaluate(data, time.time())["holds"]), {
            "externalAuthor", "hundred.physicalDevices", "partition.disconnected",
            "tens.inputP95Ms", "tens.errors", "maxIncrease",
        })

    def test_strict_scope_and_bounds(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "trial"
            for bad in [b'{"schema":1,"schema":1}', b"x" * (q.LIMIT + 1)]:
                p.write_bytes(bad)
                with self.assertRaises(ValueError):
                    q.load(p)
            record = sample()
            p.write_text(json.dumps(record))
            _, digest = q.load(p)
            self.assertEqual(q.require(p, digest, record), digest)
            self.assertFalse(q.evaluate(record, record["expiresAt"])["ready"])
            self.assertFalse(q.evaluate(record, record["approvalExpiresAt"])["ready"])
            for field in ("main", "catalogSha256", "sequence", "publisherKey", "issuedAt", "expiresAt"):
                with self.assertRaises(ValueError):
                    q.require(p, digest, {**record, field: None})
            with self.assertRaises(ValueError):
                q.evaluate({**record, "participantEmail": "redacted"}, time.time())
            p.write_text(json.dumps(record) + " ")
            with self.assertRaises(ValueError):
                q.require(p, digest, record)

    def test_public_command_refuses_missing_approval_before_any_signer(self):
        import contextlib
        import io
        import publish
        from unittest.mock import patch
        flags = ("pr head namespace version expect-sha256 key sequence issued-at expires-at "
                 "hgs signer evidence publisher").split()
        args = [value for flag in flags for value in ("--" + flag, "1")]
        for extra in ([], ["--public-qualification", "trial"], ["--expect-qualification-sha256", "9" * 64]):
            with patch.object(publish, "run") as run, contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as error:
                    publish.main([*args, *extra], public=True)
                self.assertEqual(error.exception.code, 2)
                run.assert_not_called()
