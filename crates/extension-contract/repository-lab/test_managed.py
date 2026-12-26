"""One real HTTPS mirror and one fresh native process per managed operation."""

from hashlib import sha256
import json
import os
from pathlib import Path
import socket
import ssl
import subprocess
from tempfile import TemporaryDirectory
import time
import unittest
from unittest.mock import patch

from editions import Publisher, tool_path
from managed import HOST, ManagedLab, NAMESPACE, publish


class FixtureTests(unittest.TestCase):
    def test_https_is_private_and_checks_the_operator_hostname(self):
        with ManagedLab() as lab:
            self.assertEqual(lab.directory.stat().st_mode & 0o777, 0o700)
            for name in ("mirror.json", "trust.json"):
                self.assertEqual((lab.directory / name).stat().st_mode & 0o777, 0o600)
            trust = (lab.directory / "trust.json").read_bytes()
            self.assertEqual(lab.source, sha256(trust).hexdigest())
            config = lab.mirror.descriptor
            self.assertEqual(config["ip"], "127.0.0.1")
            tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            tls.load_verify_locations(cadata=bytes.fromhex(config["caDer"]))
            with socket.socket() as sock:
                sock.settimeout(3)
                sock.connect((config["ip"], config["port"]))
                with tls.wrap_socket(sock, server_hostname=HOST) as connection:
                    connection.sendall(
                        f"GET /metadata/timestamp.json HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n".encode()
                    )
                    with connection.makefile("rb") as stream:
                        headers, body = stream.read().split(b"\r\n\r\n", 1)
                    self.assertTrue(headers.startswith(b"HTTP/1.1 200 "))
                    self.assertIn(f"Content-Length: {len(body)}".encode(), headers)
                    self.assertEqual(body, lab.files["/metadata/timestamp.json"])
            lab.command("update")
            self.assertEqual(trust, (lab.directory / "trust.json").read_bytes())
            lab.command("recover")
            self.assertNotEqual(trust, (lab.directory / "trust.json").read_bytes())
            self.assertEqual(lab.edition, 42)
        self.assertFalse(lab.home.exists())


@unittest.skipUnless(os.environ.get("ZERUS_LAB_SESSION_TEST") == "1", "run.sh compare")
class ManagedTests(unittest.TestCase):
    def setUp(self):
        self.lab = self.enterContext(ManagedLab())
        self.home = self.lab.home
        self.server = self.lab.mirror

    def call(self, action, **args):
        tool = tool_path().with_name("managed-session")
        reply = subprocess.run(
            [tool, self.home], input=json.dumps(dict(action=action, **args)).encode(),
            stdout=subprocess.PIPE, timeout=40, check=True,
        )
        return json.loads(reply.stdout)

    def selection(self):
        info = self.call("status")
        return dict(current=info["saved"], mirrorId=info["config"]["mirrorId"])

    def review(self):
        args = dict(self.selection(), fingerprint=self.lab.source)
        check = self.call("check", **args)
        review_id = check.pop("reviewId")
        self.assertRegex(review_id, r"^[0-9a-f]{64}$")
        self.assertEqual(check, dict(
            source=self.lab.source, publicKey=self.lab.publisher.key,
            namespace=NAMESPACE, rootSha256=sha256(self.lab.repo.bootstrap).hexdigest(),
            validUntil=self.lab.trust["validUntil"],
            lastAccepted=self.lab.edition, digest=sha256(self.lab.payload).hexdigest(),
        ))
        return dict(args, reviewId=review_id, digest=check["digest"], edition=check["lastAccepted"])

    def unreviewed(self):
        return dict(
            self.selection(), fingerprint=self.lab.source, reviewId="0" * 64,
            edition=self.lab.edition, digest=sha256(self.lab.payload).hexdigest(),
        )

    def apply(self):
        args = self.review()
        self.assertEqual(self.call("status")["saved"], args["current"])
        self.server.requests.clear()
        accepted = self.call("apply", **args)
        self.assertTrue(any(path.startswith("/targets/kiln/") for path in self.server.requests))
        self.assertEqual(accepted["source"], self.lab.source)
        self.assertEqual(accepted["lastAccepted"], self.lab.edition)
        info = self.call("status")
        self.assertEqual(info["saved"], accepted)
        self.assertTrue(info["config"]["matches"])
        self.assertTrue(info["cached"])
        self.assertEqual(info["checked"]["digest"], args["digest"])
        return accepted

    def test_enrollment_matches_independent_anchor_and_exact_bytes(self):
        info = self.call("status")
        self.assertIsNone(info["saved"])
        self.assertFalse(info["cached"])
        self.assertIsNone(info["issue"])
        config = info["config"]
        self.assertEqual(config["address"], self.server.origin)
        self.assertEqual(config["namespace"], NAMESPACE)
        self.assertEqual(config["rootSha256"], sha256(self.lab.repo.bootstrap).hexdigest())
        self.assertNotIn(self.lab.source, json.dumps(info))
        self.assertEqual(self.call("check", **self.selection(), fingerprint="0" * 64), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        args = self.review()
        wrong = dict(args, digest="0" * 64)
        self.assertEqual(self.call("apply", **wrong), {"error": "changed"})
        args = self.review()
        self.lab.command("update")
        self.assertIn("error", self.call("apply", **args))
        self.assertIsNone(self.call("status")["saved"])
        self.assertFalse(self.call("status")["cached"])

    def test_apply_requires_successful_review_for_enrollment_and_replacement(self):
        self.assertIn("error", self.call("apply", **self.unreviewed()))
        self.assertEqual(self.server.requests, [])
        self.lab.command("cut")
        self.assertIn("error", self.call("check", **self.selection(), fingerprint=self.lab.source))
        self.server.cut = None
        self.server.requests.clear()
        self.assertIn("error", self.call("apply", **self.unreviewed()))
        self.assertIsNone(self.call("status")["saved"])
        self.assertEqual(self.server.requests, [])
        saved = self.apply()
        self.lab.command("recover")
        self.server.requests.clear()
        self.assertIn("error", self.call("apply", **self.unreviewed()))
        self.assertEqual(self.call("status")["saved"], saved)
        self.assertEqual(self.server.requests, [])

    def test_preview_is_short_lived_exact_and_single_use_even_after_failure(self):
        pending = self.home / "managed-source/pending.json"
        args = self.review()
        self.assertNotIn(self.lab.source.encode(), pending.read_bytes())
        pending.unlink()
        self.server.requests.clear()
        self.assertEqual(self.call("apply", **args), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        for offset, reason in ((-601, "expired"), (3600, "clock")):
            args = self.review()
            stamp = json.loads(pending.read_bytes())
            stamp["reviewed_at"] += offset
            publish(pending, stamp)
            self.server.requests.clear()
            self.assertEqual(self.call("apply", **args), {"error": reason})
            self.assertEqual(self.server.requests, [])
        args = self.review()
        self.lab.command("restore")  # Same edition, newer repository metadata.
        self.assertEqual(self.call("apply", **args), {"error": "changed"})
        args = self.review()
        self.lab.command("cut")
        self.assertIn("error", self.call("apply", **args))
        self.server.cut = None
        self.server.requests.clear()
        self.assertEqual(self.call("apply", **args), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        self.assertIsNone(self.call("status")["saved"])

    def test_stale_window_cannot_submit_or_cancel_the_newer_preview(self):
        first = self.review()
        second = self.review()
        self.assertNotEqual(first["reviewId"], second["reviewId"])
        self.server.requests.clear()
        self.assertEqual(self.call("apply", **first), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        self.assertEqual(self.call("apply", **second)["lastAccepted"], 40)

    def test_mirror_restart_preserves_trust_and_requires_new_address(self):
        saved = self.apply()
        selection = self.selection()
        self.lab.command("offline")
        self.lab.command("online")
        self.assertEqual(self.call("open", **selection), {"error": "changed"})
        self.assertEqual(self.call("status")["saved"], saved)
        self.assertEqual(self.lab.mirror.requests, [])
        self.assertEqual(self.call("open", **self.selection())["text"].encode(), self.lab.payload)

    def test_mirror_change_requires_fresh_review_and_never_grants_new_trust(self):
        args = self.review()
        other = self.enterContext(ManagedLab())
        descriptor = self.lab.directory / "mirror.json"
        publish(descriptor, other.mirror.descriptor)
        self.assertEqual(self.call("apply", **args), {"error": "changed"})
        self.assertEqual(other.mirror.requests, [])
        self.assertIn("error", self.call("apply", **self.unreviewed()))
        self.assertEqual(other.mirror.requests, [])
        self.assertIn("error", self.call("check", **self.selection(), fingerprint=self.lab.source))
        self.assertIsNone(self.call("status")["saved"])
        self.assertFalse(any(path.startswith("/targets/") for path in other.mirror.requests))
        for change in (dict(host="wrong.example.org"), dict(caDer=other.mirror.descriptor["caDer"])):
            self.server.requests.clear()
            publish(descriptor, {**self.server.descriptor, **change})
            self.assertIn("error", self.call("check", **self.selection(), fingerprint=self.lab.source))
            self.assertEqual(self.server.requests, [])

    def test_interruption_rotation_rollback_revocation_and_offline(self):
        saved = self.apply()
        first = self.lab.files
        self.lab.command("update")
        updated = self.lab.files
        self.lab.command("cut")
        self.assertIn("error", self.call("open", **self.selection()))
        partial = self.call("status")
        self.assertTrue(partial["cached"])
        self.assertEqual(partial["saved"]["lastAccepted"], 40)
        self.assertNotEqual(partial["saved"]["revision"], saved["revision"])
        self.assertIsNone(partial["checked"])
        self.assertEqual(self.call("forget", current=saved), {"error": "changed"})
        self.server.cut = None
        review = self.call("open", **self.selection())
        self.assertEqual(review["text"].encode(), self.lab.payload)
        self.assertEqual(review["publicKey"], self.lab.publisher.key)
        checkpoint = self.call("status")["saved"]
        self.assertEqual(checkpoint["lastAccepted"], 41)
        self.assertEqual(checkpoint["source"], review["source"])
        self.server.files = first
        self.assertEqual(self.call("open", **self.selection()), {"error": "metadata"})
        self.lab.command("revoke")
        self.server.requests.clear()
        self.assertEqual(self.call("open", **self.selection()), {"error": "delegation"})
        self.assertFalse(any(path.startswith("/targets/") for path in self.server.requests))
        self.server.files = updated
        self.assertEqual(self.call("open", **self.selection()), {"error": "metadata"})
        self.assertEqual(self.call("forget", current=checkpoint), {"error": "changed"})
        self.lab.command("offline")
        status = self.call("status")
        self.assertTrue(status["cached"])
        self.assertEqual(status["saved"]["lastAccepted"], 41)
        self.assertIn("error", self.call("open", **self.selection()))
        self.assertIsNone(self.call("forget", current=status["saved"]))
        self.assertIsNone(self.call("status")["saved"])
        self.assertFalse(self.call("status")["cached"])

    def test_package_proof_survives_repeat_checks_but_expires_on_update_and_forget(self):
        self.apply()
        selection = self.selection()
        review = self.call("open", **selection)
        proof = dict(source=review["source"], revision=review["revision"], mirrorId=selection["mirrorId"])
        for _ in range(2):
            self.server.requests.clear()
            self.assertEqual(self.call("recheck", **proof), review)
            self.assertTrue(any(p.startswith("/targets/kiln/") for p in self.server.requests))
        self.lab.command("update")
        review = self.call("open", **self.selection())
        self.server.requests.clear()
        self.assertEqual(self.call("recheck", **proof), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        proof["revision"] = review["revision"]
        self.assertIsNone(self.call("forget", current=self.selection()["current"]))
        self.assertEqual(self.call("recheck", **proof), {"error": "changed"})
        self.assertEqual(self.server.requests, [])

    def test_install_requires_new_review_if_only_the_chain_changed_during_recheck(self):
        self.apply()
        selection = self.selection()
        review = self.call("open", **selection)
        proof = dict(source=review["source"], revision=review["revision"], mirrorId=selection["mirrorId"])
        self.lab.repo.rotate_root()
        self.lab.command("restore")
        self.assertEqual(self.call("recheck", **proof), {"error": "changed"})
        fresh = self.call("open", **self.selection())
        self.assertEqual(fresh["text"], review["text"])
        self.assertNotEqual(fresh["revision"], review["revision"])
        proof["revision"] = fresh["revision"]
        self.assertEqual(self.call("recheck", **proof), fresh)

    def test_lost_publisher_requires_independent_later_replacement(self):
        saved = self.apply()
        first_key = self.lab.publisher.key
        self.lab.command("recover")
        self.assertNotEqual(first_key, self.lab.publisher.key)
        self.server.requests.clear()
        self.assertFalse(self.call("status")["config"]["matches"])
        self.assertEqual(self.call("open", **self.selection()), {"error": "changed"})
        self.assertEqual(self.call("check", **self.selection(), fingerprint=saved["source"]), {"error": "changed"})
        self.assertEqual(self.server.requests, [])
        self.lab.issue(40)
        self.lab.checkpoint()
        self.assertIn("error", self.call("check", **self.selection(), fingerprint=self.lab.source))
        self.assertEqual(self.call("status")["saved"], saved)
        self.lab.issue(42)
        self.lab.checkpoint()
        self.server.files = self.lab.files
        replacement = self.apply()
        self.assertNotEqual(saved["source"], replacement["source"])
        self.assertEqual(self.call("forget", current=saved), {"error": "changed"})

    def test_no_current_data_from_expired_foreign_or_wrongly_delegated_offers(self):
        self.apply()
        with patch("editions.time.time", return_value=time.time() + 3600):
            self.lab.issue(41)
        self.server.files = self.lab.files
        self.assertIn("error", self.call("open", **self.selection()))
        self.lab.issue(41, expired=True)
        self.server.files = self.lab.files
        self.assertIn("error", self.call("open", **self.selection()))
        foreign = Publisher().issue(tool_path(), 42, namespace=NAMESPACE)
        self.server.files = self.lab.repo.publish(foreign, namespace=NAMESPACE)
        self.assertEqual(self.call("open", **self.selection()), {"error": "publisher"})
        self.server.files = self.lab.repo.publish(self.lab.payload, namespace="other")
        self.assertIn("error", self.call("open", **self.selection()))
        self.assertEqual(self.call("status")["saved"]["lastAccepted"], 40)

    def test_cache_damage_and_disk_failure_never_authorize_an_install(self):
        saved = self.apply()
        store = self.home / "managed-source"
        receipt = store / "last-check.json"
        old_timing = receipt.read_bytes()
        receipt.unlink()
        info = self.call("status")
        self.assertIsNone(info["checked"])
        self.assertEqual(info["saved"], saved)
        self.assertTrue(info["cached"])
        # A directory blocks atomic replacement of the inactive slot, even as root.
        inactive = store / "catalog-b.json"
        inactive.mkdir()
        self.lab.command("update")
        self.assertEqual(self.call("open", **self.selection()), {"error": "storage"})
        info = self.call("status")
        self.assertTrue(info["cached"])
        self.assertEqual(info["saved"]["lastAccepted"], 40)
        inactive.rmdir()
        self.assertEqual(self.call("open", **self.selection())["text"].encode(), self.lab.payload)
        receipt.write_bytes(old_timing)
        self.assertIsNone(self.call("status")["checked"])
        inactive.write_bytes(b"corrupt")
        info = self.call("status")
        self.assertEqual(info["saved"]["lastAccepted"], 41)
        self.assertFalse(info["cached"])
        self.assertEqual(self.call("open", **self.selection())["text"].encode(), self.lab.payload)
        self.assertTrue(self.call("status")["cached"])

    def test_no_redirect_or_oversized_metadata_on_https(self):
        saved = self.apply()
        other = self.enterContext(ManagedLab())
        timestamp = "/metadata/timestamp.json"
        self.server.redirect = (timestamp, other.mirror.origin + timestamp)
        self.assertIn("error", self.call("open", **self.selection()))
        self.assertEqual(other.mirror.requests, [])
        self.server.redirect = None
        self.server.files[timestamp] = b"x" * ((32 << 10) + 1)
        self.assertEqual(self.call("open", **self.selection()), {"error": "limits"})
        self.assertEqual(self.call("status")["saved"], saved)

    def test_missing_rotation_or_unendorsed_root_cannot_overwrite_saved_state(self):
        self.apply()
        self.lab.repo.rotate_root()
        self.lab.repo.rotate_root()
        self.lab.issue(41)
        self.server.files = self.lab.files.copy()
        del self.server.files["/metadata/2.root.json"]
        self.assertEqual(self.call("open", **self.selection()), {"error": "metadata"})
        self.assertEqual(self.call("status")["saved"]["lastAccepted"], 40)
        self.server.files = self.lab.files
        self.assertEqual(self.call("open", **self.selection())["text"].encode(), self.lab.payload)
        self.lab.repo.rotate_root(endorsed=False)
        self.lab.issue(42)
        self.server.files = self.lab.files
        self.assertEqual(self.call("open", **self.selection()), {"error": "metadata"})
        self.assertEqual(self.call("status")["saved"]["lastAccepted"], 41)

    def test_partial_loss_blocks_use_and_a_fresh_profile_needs_a_current_checkpoint(self):
        self.apply()
        self.lab.command("update")
        self.call("open", **self.selection())
        saved = self.selection()
        self.assertEqual(saved["current"]["lastAccepted"], 41)
        (self.home / "managed-source/state.json").unlink()
        self.server.requests.clear()
        self.assertEqual(self.call("status"), {"error": "storage"})
        self.assertEqual(self.call("open", **saved), {"error": "storage"})
        self.assertEqual(self.server.requests, [])
        # Simulate complete profile loss in an entirely separate disposable home.
        self.home = Path(self.enterContext(TemporaryDirectory()))
        directory = self.home / ".config/hgs/extension-source"
        directory.mkdir(mode=0o700, parents=True)
        publish(directory / "mirror.json", self.server.descriptor)
        old = publish(directory / "trust.json", self.lab.trust)
        self.assertIsNone(self.call("status")["saved"])
        self.assertIn("error", self.call("check", **self.selection(), fingerprint=old))
        for offset, reason in ((-1, "expired"), (31 * 86400, "clock")):
            pin = publish(directory / "trust.json", dict(self.lab.trust, validUntil=int(time.time()) + offset))
            self.server.requests.clear()
            self.assertEqual(self.call("check", **self.selection(), fingerprint=pin), {"error": reason})
            self.assertEqual(self.server.requests, [])
        self.lab.checkpoint()
        publish(directory / "trust.json", self.lab.trust)
        self.assertEqual(self.apply()["lastAccepted"], 41)
