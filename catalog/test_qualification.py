"""Synthetic release exercises. No test record is a pilot result."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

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


def bundle(path, record):
    root = path.parent / "artifacts"
    root.mkdir(mode=0o700)

    def evidence(name):
        blob = b"private synthetic evidence " + name.encode()
        pin = hashlib.sha256(blob).hexdigest()
        out = root / pin
        out.write_bytes(blob)
        out.chmod(0o600)
        return pin

    record["evidence"] = {name: evidence(name) for name in q.CHECKS}
    for key in q.TRIALS:
        record["trials"][key]["evidence"] = evidence(key)
    path.write_text(json.dumps(record))
    path.chmod(0o600)
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(path, code):
    run = subprocess.run([sys.executable, "-B", q.__file__, "--check", path],
                         text=True, capture_output=True, timeout=10)
    assert run.returncode == code, run
    assert not run.stderr and str(path.parent) not in run.stdout and "synthetic" not in run.stdout
    return json.loads(run.stdout)


class Qualification(unittest.TestCase):
    def test_no_defaults_no_simulated_substitution(self):
        result = q.evaluate(q.template(), time.time())
        self.assertFalse(result["ready"])
        self.assertIn("ownerHold", result["holds"])
        data = sample()
        self.assertEqual(q.evaluate(data, time.time())["holds"], ["unverifiedArtifacts"])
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
            p = Path(d).resolve() / "trial"
            for bad in [b'{"schema":1,"schema":1}', b"x" * (q.LIMIT + 1)]:
                p.write_bytes(bad)
                p.chmod(0o600)
                with self.assertRaises(ValueError):
                    q.check(p)
            record = sample()
            digest = bundle(p, record)
            self.assertEqual(q.load(p), (record, digest))
            self.assertEqual(q.require(p, digest, record), digest)
            self.assertIn("editionWindow", q.evaluate(record, record["expiresAt"])["holds"])
            self.assertIn("reviewWindow", q.evaluate(record, record["approvalExpiresAt"])["holds"])
            for field in ("main", "catalogSha256", "sequence", "publisherKey", "issuedAt", "expiresAt"):
                with self.assertRaises(ValueError):
                    q.require(p, digest, {**record, field: None})
            with self.assertRaises(ValueError):
                q.evaluate({**record, "participantEmail": "redacted"}, time.time())
            p.write_text(json.dumps(record) + " ")
            with self.assertRaises(ValueError):
                q.require(p, digest, record)

    def test_syntactic_pins_alone_cannot_open_and_exact_failures_are_machine_readable(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d).resolve() / "trial"
            data = sample()
            p.write_text(json.dumps(data))
            p.chmod(0o600)
            report = command(p, 1)
            self.assertFalse(report["ready"])
            self.assertEqual(report["artifacts"]["verified"], 0)
            self.assertEqual(report["artifacts"]["failures"]["evidence.externalAuthor"], "missing")
            with self.assertRaisesRegex(ValueError, "held"):
                q.require(p, report["sha256"], data)
            digest = bundle(p, data)
            report = command(p, 0)
            self.assertTrue(report["ready"])
            self.assertEqual(report["sha256"], digest)
            self.assertEqual(report["artifacts"], {"required": 30, "verified": 30, "failures": {}})
            folder = p.parent / "artifacts"
            (folder / data["evidence"]["externalAuthor"]).write_bytes(b"edited")
            (folder / data["trials"]["tens"]["evidence"]).unlink()
            data["evidence"]["arch"] = "../../synthetic"
            p.write_text(json.dumps(data))
            report = command(p, 1)
            self.assertEqual(report["artifacts"]["failures"], {
                "evidence.arch": "invalidPin", "evidence.externalAuthor": "digestMismatch",
                "trials.tens.evidence": "missing"})
            self.assertEqual(set(report["holds"]), {"arch", "externalAuthor", "tens.evidence"})

    def test_rejects_non_private_roots_links_special_files_and_unbounded_reads(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d).resolve()
            folder = base / "pilot"
            folder.mkdir(mode=0o700)
            p = folder / "trial"
            data = sample()
            bundle(p, data)
            artifact = folder / "artifacts" / data["evidence"]["externalAuthor"]
            original = base / "copy"
            artifact.rename(original)
            for kind in ("link", "hardlink", "fifo", "empty", "large", "shared"):
                with self.subTest(kind=kind):
                    if kind == "link":
                        artifact.symlink_to(original)
                    elif kind == "hardlink":
                        os.link(original, artifact)
                    elif kind == "fifo":
                        os.mkfifo(artifact, mode=0o600)
                    else:
                        artifact.touch(mode=0o600)
                        if kind == "shared":
                            artifact.write_bytes(original.read_bytes())
                            artifact.chmod(0o644)
                        elif kind == "large":
                            with artifact.open("wb") as stream:
                                stream.truncate(q.files.ARTIFACT_LIMIT + 1)
                    self.assertIn("evidence.externalAuthor", command(p, 1)["artifacts"]["failures"])
                    artifact.unlink()
            original.rename(artifact)
            (base / "alias").symlink_to(folder)
            command(base / "alias/trial", 2)
            (folder / "link").symlink_to(p)
            command(folder / "link", 2)
            folder.chmod(0o755)
            self.assertEqual(command(p, 2)["detail"], "notPrivate")
            folder.chmod(0o700)
            artifact.parent.rename(base / "actual")
            artifact.parent.symlink_to(base / "actual")
            self.assertEqual(command(p, 1)["artifacts"]["verified"], 0)

    def test_shared_blob_checked_once_per_pass_with_bounded_reads_and_change_detection(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d).resolve() / "trial"
            data = sample()
            bundle(p, data)
            payload = b"x" * (2 * q.files.CHUNK + 11)
            shared = hashlib.sha256(payload).hexdigest()
            artifact = p.parent / "artifacts" / shared
            artifact.write_bytes(payload)
            artifact.chmod(0o600)
            data["evidence"] = dict.fromkeys(q.CHECKS, shared)
            p.write_text(json.dumps(data))
            with patch.object(os, "read", wraps=os.read) as reads:
                self.assertTrue(q.check(p)["ready"])
                lengths = [call.args[1] for call in reads.call_args_list]
                self.assertEqual(max(lengths), q.files.CHUNK)
                self.assertEqual(lengths.count(q.files.CHUNK), 2)
            read = q.files.read

            def changed(root, name, limit, consume):
                result = read(root, name, limit, consume)
                if name == shared:
                    artifact.write_bytes(b"changed")
                return result
            with patch.object(q.files, "read", changed):
                report = q.check(p)
                self.assertFalse(report["ready"])
                self.assertEqual(report["artifacts"]["failures"]["evidence.arch"], "changed")

    def test_bad_approval_never_scans_artifacts_and_bundle_must_stay_bound(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d).resolve() / "trial"
            data = sample()
            digest = bundle(p, data)
            with patch.object(q.files, "verify") as verify:
                for bad, release in (("9" * 64, data), (digest, {**data, "sequence": 13})):
                    with self.assertRaisesRegex(ValueError, "held"):
                        q.require(p, bad, release)
                verify.assert_not_called()
            verify = q.files.verify

            def rebind(root, pins):
                result = verify(root, pins)
                p.rename(p.with_suffix(".before"))
                p.write_text(json.dumps(data))
                p.chmod(0o600)
                return result

            with patch.object(q.files, "verify", rebind), self.assertRaisesRegex(ValueError, "held"):
                q.require(p, digest, data)

    def test_rejects_untrusted_record_without_echoing_keys_or_contents(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d).resolve() / "trial"
            p.write_text('{"synthetic":"private","synthetic":"secret"}')
            p.chmod(0o600)
            self.assertEqual(command(p, 2), {
                "schema": 1, "ready": False, "holds": ["invalidEvidence"], "detail": "invalidRecord",
            })
            p.chmod(0o644)
            self.assertEqual(command(p, 2)["detail"], "notPrivate")

    def test_public_command_refuses_missing_approval_before_any_signer(self):
        import contextlib
        import io
        import publish
        flags = ("pr head namespace version expect-sha256 key sequence issued-at expires-at "
                 "hgs signer evidence publisher").split()
        args = [value for flag in flags for value in ("--" + flag, "1")]
        for extra in ([], ["--public-qualification", "trial"], ["--expect-qualification-sha256", "9" * 64]):
            with patch.object(publish, "run") as run, contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as error:
                    publish.main([*args, *extra], public=True)
                self.assertEqual(error.exception.code, 2)
                run.assert_not_called()
