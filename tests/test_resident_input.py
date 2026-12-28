"""One real terminal submission to scripted Codex, with no production test hook.

Build both hgs and its unit test binary, then set HGS_TEST_BIN and
ZERUS_RESIDENT_TEST_BIN to those exact executables and run this file.
"""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
import uuid

import receipt_locator
import test_pause


TEST = "extension_tools::service::resident::fixture::confirmed_message"
TEST_BIN = os.environ.get("ZERUS_RESIDENT_TEST_BIN")
TEXT = b"One reviewed local resident message"
SCRIPT = r'''
import tty
rollout = home / ".codex" / "sessions" / f"rollout-{sid}.jsonl"
rollout.parent.mkdir(parents=True, exist_ok=True)
rollout.write_text(json.dumps({"type":"session_meta","payload":{"id":sid,"cwd":os.getcwd()}}) + "\n")
with rollout.open("rb") as held:
    event("SessionStart", transcript_path=str(rollout))
    event("Stop", transcript_path=str(rollout), last_assistant_message="Private fixture only")
    tty.setraw(0)
    sys.stdout.write("\x1b[2J\x1b[H\x1b[?2004h› ")
    sys.stdout.flush()
    with (home / "resident-input-log").open("ab", buffering=0) as log:
        while data := os.read(0, 4096):
            log.write(data)
'''


class ResidentHarness(test_pause.Harness):
    def setUp(self):
        previous = tempfile.tempdir
        try:
            tempfile.tempdir = "/tmp"
            super().setUp()
        finally:
            tempfile.tempdir = previous

    def prepare(self):
        self.assertEqual(Path(self.socket).parent, self.root)
        self.assertTrue(self.root.is_dir())
        self.assertFalse(Path(self.socket).exists())
        self.env.update({f"XDG_{key}_HOME": str(self.root / key.lower())
                         for key in ("CONFIG", "STATE", "DATA", "CACHE")})
        prefix, marker, _ = test_pause.AGENT.partition('event("SessionStart")\nfor line in sys.stdin:')
        self.assertTrue(marker)
        self.script("codex", prefix + SCRIPT)
        name = self.start("codex", "resident-fixture")
        log = self.root / "resident-input-log"
        self.wait(log.is_file)
        record = self.binding(name)
        target = dict(name=name, sessionId=record["session_id"], runId=record["run_id"],
                      conversationId=record["conversation_id"])
        state = self.root / "state"
        path = state / (hashlib.sha256(name.encode()).hexdigest() + ".json")
        self.assertEqual(json.loads(path.read_bytes()), record)

        def save(changed):
            staging = path.with_suffix(".tmp-fixture")
            staging.write_text(json.dumps(changed))
            staging.chmod(0o600)
            staging.replace(path)

        return name, record, target, log, path, save


@unittest.skipUnless(sys.platform.startswith("linux") and test_pause.TMUX and TEST_BIN
                     and os.environ.get("HGS_TEST_BIN"), "requires private Linux hgs test binaries")
class ResidentInput(ResidentHarness):
    def phase(self, phase):
        self.assertTrue(self.root.is_dir() and Path(self.socket).is_socket())
        env = dict(self.env, RESIDENT_FIXTURE_TMUX=test_pause.TMUX, RESIDENT_FIXTURE_PHASE=phase)
        result = subprocess.run([TEST_BIN, "--exact", TEST, "--ignored", "--nocapture"],
                                text=True, capture_output=True, timeout=15, env=env,
                                pass_fds=(self.custody.writer,))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("1 passed", result.stdout)

    def test_confirmed_message(self):
        name, record, target, log, path, save = self.prepare()
        token = str(uuid.uuid4())
        (self.root / "resident-fixture.json").write_text(json.dumps([target, token, record["pid"]]))
        receipt_path = self.root / "state" / "input_receipts" / f"{token}.json"

        for change in (dict(phase="working", activity="busy"), dict(phase="approval"),
                       dict(pending_settings={"model": "fixture"}), dict(run_id=str(uuid.uuid4())),
                       dict(conversation_id=str(uuid.uuid4())), dict(active_tools={"busy": {}})):
            with self.subTest(change=change):
                save(dict(record, **change))
                self.phase("refuse")
                self.assertFalse(receipt_path.exists())
                self.assertEqual(log.read_bytes(), b"")
        save(record)
        # A newly-created private profile has no receipt coverage yet. The
        # normal question gate refuses input until the real index is ready.
        # Finish that work before testing the separate native queue check.
        receipt_locator.settle(test_pause.HGS, self.env)
        queue = self.root / ".codex" / "queue_1.sqlite"
        with contextlib.closing(sqlite3.connect(queue)) as db:
            db.execute("CREATE TABLE queued_items(id TEXT PRIMARY KEY, thread_id TEXT, payload_json TEXT)")
            db.execute("INSERT INTO queued_items VALUES(?,?,?)",
                       (str(uuid.uuid4()), record["conversation_id"], "{}"))
            db.commit()
        self.phase("refuse")
        self.assertFalse(receipt_path.exists())
        self.assertEqual(log.read_bytes(), b"")
        queue.unlink()
        self.phase("send")
        self.wait(lambda: b"\r" in log.read_bytes())
        received = log.read_bytes()
        self.assertEqual(received, b"\x1b[200~" + TEXT + b"\x1b[201~\r")
        receipt = json.loads(receipt_path.read_bytes())
        self.assertEqual(receipt["origin"], "extension")
        self.assertNotIn("sender", receipt)
        self.assertEqual(receipt["request_id"], token)
        self.assertEqual(receipt["transport"], "terminal")
        self.assertEqual(receipt["status"], "submitted")
        self.phase("recover")
        self.assertEqual(log.read_bytes(), received)


if __name__ == "__main__":
    unittest.main()
