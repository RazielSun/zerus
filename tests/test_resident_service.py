"""Resident service trial using real desktop supervision and an isolated scripted Codex.

Set HGS_TEST_BIN to the Linux CLI. Optionally point ZERUS_PULSE_WASM at a second
author's observation-only guest and ZERUS_RESIDENT_CAPTURE at a new JSON file.
"""
from contextlib import closing, contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import time
import unittest
import uuid

import test_pause
from test_resident_input import ResidentHarness

HGS = test_pause.HGS


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def encoded(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()


@unittest.skipUnless(sys.platform.startswith("linux") and test_pause.TMUX and shutil.which("clang")
                     and os.environ.get("HGS_TEST_BIN"), "requires Linux, tmux, wasm clang and hgs")
class ResidentTrial(ResidentHarness):
    @contextmanager
    def supervisor(self):
        with subprocess.Popen([HGS, "desktop", "serve", "--background"], env=self.env,
                              cwd=self.root, pass_fds=(self.custody.writer,),
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.PIPE, text=True) as process:
            try:
                yield
            finally:
                if process.poll() is None:
                    process.terminate()
                try:
                    _, err = process.communicate(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.communicate()
                    raise
                self.assertEqual(process.returncode, 0, err)

    def call(self, op="list", *, error=None, **args):
        p = subprocess.run([HGS, "extension", "resident"], input=json.dumps(dict(op=op, **args)),
                           env=self.env, cwd=self.root, capture_output=True, text=True, timeout=8)
        if error:
            self.assertEqual(p.returncode, 1, (op, p.stderr))
            self.assertEqual(json.loads(p.stderr)["error"], error)
            return
        self.assertEqual(p.returncode, 0, (op, p.stderr))
        self.assertNotIn("Private fixture", p.stdout)
        return {s["id"]: s for s in json.loads(p.stdout)["entries"]}

    def until(self, condition):
        end = time.monotonic() + 15
        while time.monotonic() < end:
            entries = self.call()
            self.assertTrue(all(e["status"] != "fault" for e in entries.values()), entries)
            if condition(entries["shift.desk"], entries.get("example.pulse")):
                return entries["shift.desk"]
            time.sleep(.10)
        self.fail(f"Services did not advance: {entries}")

    def test_trial(self):
        before = digest(HGS)
        self.env["XDG_RUNTIME_DIR"] = str(self.root)
        name, record, target, log, path, save = self.prepare()
        self.assertEqual(self.call(), {})
        db = self.root / "state/resident-services-v1/services.sqlite3"
        self.assertFalse(db.exists())
        shift = self.root / "shift.wasm"
        subprocess.run(["sh", test_pause.REPO / "examples/shift-service/build.sh", shift],
                       check=True, env=self.env, cwd=self.root, timeout=20)
        spec = dict(id="shift.desk", module=str(shift), sha256=digest(shift), target=target,
                    grants={"session.observe/1": True, "session.send.review/1": True})
        self.call("install", error="digest", **dict(spec, sha256="0" * 64))
        self.call("install", error="target", **dict(spec, target=dict(target, runId=str(uuid.uuid4()))))
        self.assertFalse(db.exists())
        first = self.call("install", **spec)["shift.desk"]
        self.assertEqual(first["status"], "paused")
        self.call("act", pin=first["pin"], id=1)
        self.call("act", pin=first["pin"], id=1, error="stale")
        pulse = os.environ.get("ZERUS_PULSE_WASM")
        if pulse:
            self.call("install", id="example.pulse", module=pulse, sha256=digest(Path(pulse)),
                      target=target, grants={"session.observe/1": True, "session.send.review/1": False})
        with self.supervisor():
            self.until(lambda s, p: s["status"] == "idle" and (not p or p["status"] == "idle"))
            save(dict(record, phase="working", activity="busy"))
            self.until(lambda s, p: s["status"] == "busy" and (not p or p["status"] == "busy"))
            save(record)
            idle = self.until(lambda s, p: s["status"] == "idle" and (not p or p["status"] == "idle"))
            self.call("act", pin=idle["pin"], id=2)
            waiting = self.until(lambda s, p: s["pending"])
            self.assertEqual(waiting["pending"]["text"], "Please review the shift brief.")
            review = dict(id=spec["id"], target=target, sha256=spec["sha256"], **waiting["pending"])
            self.call("approve", pin=waiting["pin"], review=dict(review, text="Changed"), error="review")
            self.call("approve", pin=waiting["pin"], review=review, error="consent")
            with closing(sqlite3.connect(db)) as conn:
                self.assertEqual(conn.execute("SELECT COUNT(*) FROM journal").fetchone()[0], 0)
            capture = os.environ.get("ZERUS_RESIDENT_CAPTURE")
            if capture:
                with open(capture, "x") as f:
                    json.dump(dict(entries=list(self.call().values())), f)
        self.assertEqual(self.call()["shift.desk"]["status"], "paused")
        self.call("approve", pin=waiting["pin"], review=review, error="review")
        with self.supervisor():
            fresh = self.until(lambda s, p: s["pin"] != waiting["pin"] and (
                not p or int(p["page"]["rows"][-1]["value"]) >= 1))
            self.assertEqual(fresh["pending"], waiting["pending"])
            self.call("approve", pin=waiting["pin"], review=review, error="stale")
            save(dict(record, phase="working", activity="busy"))
            busy = self.until(lambda s, p: s["status"] == "busy")
            self.call("approve", pin=busy["pin"], review=review, error="review")
            self.call("reject", pin=busy["pin"])
            rejected = self.until(lambda s, p: s["last"] and s["tab"]["rows"][0]["value"] == "Busy")
            self.assertEqual(rejected["last"]["outcome"], "refused")
            self.call("act", pin=rejected["pin"], id=3)
            save(record)
            retry = self.until(lambda s, p: s["pending"])
            self.assertNotEqual(retry["pending"]["token"], waiting["pending"]["token"])
            self.assertEqual(retry["page"]["rows"][-1]["value"], "Refused")
            save(dict(record, run_id=str(uuid.uuid4())))
            offline = self.until(lambda s, p: s["status"] == "offline")
            self.call("revoke", pin=offline["pin"])
            self.call("retire", pin=self.call()["shift.desk"]["pin"])
            save(record)
        self.assertNotIn("shift.desk", self.call())
        new = self.call("install", **spec)["shift.desk"]
        self.assertNotEqual(first["pin"]["generation"], new["pin"]["generation"])
        self.call("act", pin=first["pin"], id=1, error="stale")
        # Reconstruct the two durable interruption points in this disposable
        # registry. The original CLI is gone. Recovery has no send authority.
        for accepted in (False, True):
            with self.supervisor():
                pending = self.until(lambda s, p: s["pending"])
            token = pending["pending"]["token"]
            generation = pending["pin"]["generation"]
            review = dict(id=spec["id"], sha256=spec["sha256"], target=target,
                          token=token, text=pending["pending"]["text"])
            with closing(sqlite3.connect(db)) as conn:
                body = json.loads(conn.execute("SELECT body FROM services WHERE generation=?",
                                               (generation,)).fetchone()[0])
                self.assertEqual(body["pending"], pending["pending"])
                body["admitted"] = True
                body["pin"]["revision"] += 1
                conn.execute("UPDATE services SET body=? WHERE generation=?",
                             (encoded(body), generation))
                conn.execute("INSERT INTO journal(token,generation,review,accepted) VALUES(?,?,?,?)",
                             (token, generation, encoded(review), int(accepted)))
                conn.commit()
            with self.supervisor():
                result = self.until(lambda s, p: s["last"] and s["status"] == "idle")
                self.assertEqual(result["last"], {"token": token,
                                                "outcome": "accepted" if accepted else "unknown"})
                self.assertIsNone(result["pending"])
                self.assertFalse(result["admitted"])
                self.assertEqual(log.read_bytes(), b"")
            self.call("revoke", pin=result["pin"])
            self.call("retire", pin=self.call()["shift.desk"]["pin"])
            if not accepted:
                self.call("install", **spec)
        self.assertEqual(log.read_bytes(), b"")
        self.assertEqual(digest(HGS), before)
        print("Verified host", before, "Shift", spec["sha256"], "Pulse", digest(Path(pulse)) if pulse else "omitted")


if __name__ == "__main__":
    unittest.main()
