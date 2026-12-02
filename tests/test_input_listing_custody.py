"""Private ownership and refused cleanup for the InputTransport publisher."""

import gc
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import test_input as fixtures
import test_watch as watch


@unittest.skipUnless(sys.platform == "linux" and fixtures.TMUX, "requires a private Linux tmux")
class InputListingCustody(unittest.TestCase):
    def test_raw_watch_uses_the_owned_publisher_reaped_before_root_removal(self):
        case = watch.WatchStream("test_hello_catalog_snapshot_and_meta_match_the_listing_then_eof_ends_the_stream")
        case.setUp()
        self.addCleanup(case.doCleanups)
        worker = case._listing_worker
        self.assertFalse((case.state / "listing-metadata/enabled").exists())
        stream, _, snapshot, _ = case.start()
        self.assertEqual([item["key"] for item in snapshot["items"]], [case.key()])
        self.assertEqual(stream.close(), 0)
        coverage = case.state / "listing-coverage-v1"
        lease = (coverage / "certified-worker.lock").stat()
        descriptors = Path(f"/proc/{worker.process.pid}/fd")
        for descriptor in descriptors.iterdir():
            try:
                metadata = descriptor.stat()
            except FileNotFoundError:
                continue  # The worker may close unrelated descriptors between reads.
            if (metadata.st_dev, metadata.st_ino) == (lease.st_dev, lease.st_ino):
                break
        else:
            self.fail("the fixture child does not hold the listing publisher lease")
        self.assertFalse((coverage / "certified-attempt.json").exists(), "raw Watch spawned a detached worker")

        remove = shutil.rmtree
        removed = []

        def verify_before_removal(path, *args, **kwargs):
            if Path(path) == case.root:
                self.assertEqual(worker.process.returncode, 0)
                self.assertTrue((case.state / "listing-metadata/disabled").exists())
                worker.verify_gate()
                removed.append(path)
            return remove(path, *args, **kwargs)

        with patch.object(shutil, "rmtree", side_effect=verify_before_removal):
            case.tearDown()
        self.assertEqual(removed, [case.root])
        self.assertFalse(case.root.exists())
        self.assertIsNone(worker.gate)

    def test_unconfirmed_publisher_exit_retains_the_root_after_fixture_release(self):
        with tempfile.TemporaryDirectory(prefix="hgs-input-worker-hold-") as directory:
            wrapper = Path(directory) / "hgs"
            release = Path(directory) / "release"
            wrapper.write_text(f"""#!{sys.executable}
import os, sys, time
from pathlib import Path

if sys.argv[1:] == ["__state", "listing-metadata-worker"]:
    Path("fixture-worker-ready").touch()
    release = Path({str(release)!r})
    deadline = time.monotonic() + 10
    while not release.exists() and time.monotonic() < deadline:
        time.sleep(0.01)
    if not release.exists():
        sys.exit(1)
    Path("listing-metadata/late-publication").touch()
else:
    os.execv({str(fixtures.HGS)!r}, [{str(fixtures.HGS)!r}, *sys.argv[1:]])
""")
            wrapper.chmod(0o700)
            case = fixtures.InputTransport("test_empty_claude_prompt_is_supported")
            with patch.object(fixtures, "HGS", wrapper):
                case.setUp()
            worker = case._listing_worker
            root, state = case.root, case.state
            index = state / "listing-metadata"
            try:
                index.mkdir(mode=0o700)
                (index / "enabled").write_text("1\n")
                (index / "enabled").chmod(0o600)
                case.wait_for((state / "fixture-worker-ready").exists)
                gate = worker.gate
                with patch.object(worker, "WAIT_SECONDS", 0.02):
                    with self.assertRaises(subprocess.TimeoutExpired):
                        case.tearDown()
                self.assertTrue((index / "disabled").exists())
                self.assertIsNone(worker.process.poll())
                self.assertTrue(worker.process.stdin.closed)
                with self.assertRaises(OSError):
                    os.fstat(gate)
                self.assertTrue(case.doCleanups())
                del case
                gc.collect()
                self.assertTrue(root.is_dir())
                release.touch()
                self.assertEqual(worker.process.wait(timeout=5), 0)
                self.assertTrue((index / "late-publication").is_file())
            finally:
                release.touch()
                worker.process.wait(timeout=5)
                if root.exists():
                    shutil.rmtree(root)
