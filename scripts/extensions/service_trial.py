#!/usr/bin/env python3
"""Exercise the real Linux service host and compiler in a disposable, offline lab."""
import argparse
from contextlib import closing, contextmanager
import hashlib
import json
import os
from pathlib import Path
import selectors
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class Trial:
    def __init__(self, binary, root, module, name, *, observe=True, send=True, error=None):
        self.directory = root / name
        self.cli = [binary, "extension", "service", self.directory]
        self.env = dict(HOME=str(root), PATH=os.defpath, XDG_STATE_HOME=str(root / "state"))
        self.frames = []
        self.pin = None
        self.call("install", id="shift.desk", sha256=digest(module), module=str(module),
                  session=20000, grants={"fixture.observe/1": observe, "fixture.send/1": send}, error=error)

    def body(self, op, **args):
        if op not in ("install", "show"):
            args.setdefault("pin", self.pin)
        return json.dumps(dict(args, op=op)).encode()

    def call(self, op, error=None, **args):
        result = subprocess.run(self.cli, input=self.body(op, **args), env=self.env,
                                capture_output=True, timeout=6)
        if error:
            assert result.returncode == 1 and json.loads(result.stderr)["error"] == error, (op, result)
            return
        assert result.returncode == 0 and not result.stderr, (op, result)
        reply = json.loads(result.stdout)
        assert reply["synthetic"] and "state" not in reply
        if reply["pin"] != self.pin:
            self.frames.append(reply)
            self.pin = reply["pin"]
        return reply

    @contextmanager
    def pause(self, op, point, **args):
        with subprocess.Popen(self.cli, env=dict(self.env, HGS_SERVICE_LAB_PAUSE=point),
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                proc.stdin.write(self.body(op, **args))
                proc.stdin.close()
                with selectors.DefaultSelector() as selector:
                    selector.register(proc.stderr, selectors.EVENT_READ)
                    assert selector.select(5) and proc.stderr.readline() == f"lab:{point}\n".encode(), point
                yield proc
            finally:
                if proc.poll() is None:
                    proc.kill()
                proc.wait(timeout=5)

    def idle(self):
        self.call("fixture", cursor=1, status=1)
        return self.call("observe")

    def ready(self):
        self.idle()
        return self.call("supervise")["pending"]

    @contextmanager
    def db(self):
        with closing(sqlite3.connect(self.directory / "service.sqlite3")) as db, db:
            yield db


def run(binary, root, module):
    def lab(name, **options):
        return Trial(binary, root, module, name, **options)

    live = lab("live")
    initial = live.pin
    live.call("act", id=2, error="command")
    live.call("act", id=1)
    live.call("act", id=1, pin=initial, error="stale")
    assert live.idle()["wakeAt"] is None
    live.call("act", id=2)
    live.call("fixture", cursor=3, status=2)
    live.call("supervise", error="cursor")
    live.call("observe", error="gap")
    assert live.call("snapshot")["wakeAt"] is None
    live.call("observe", error="cursor")
    live.call("fixture", cursor=4, status=1)
    live.call("observe")
    with live.pause("supervise", "prepared"):
        live.call("supervise", error="busy")
        assert live.call("show")["pending"] is None
    with live.pause("supervise", "committed"):
        original = live.call("show")["pending"]
    assert original["text"] == "Please review the shift brief."
    live.call("approve", review=dict(original, text="Different"), error="review")
    live.call("approve", review=dict(original, target={"session": 1, "run": "run-1"}), error="review")
    assert live.call("reject")["last"]["outcome"] == "refused"
    live.call("act", id=3)
    current = live.call("supervise")["pending"]
    assert current["token"] != original["token"]
    live.call("approve", review=original, error="review")
    before = live.pin
    with live.pause("approve", "delivered", review=current):
        live.call("show")
        live.call("resume", error="busy")
    admitted = live.call("show")
    assert admitted["admitted"] and admitted["delivered"] == 1
    live.call("approve", pin=before, review=current, error="stale")
    live.call("approve", review=current, error="review")
    final = live.call("resume")
    assert final["last"] == {"outcome": "accepted", "token": current["token"]}
    assert final["page"]["rows"][1]["value"] == "Accepted"
    live.call("resume", error="command")
    assert live.call("show")["delivered"] == 1
    with live.db() as db:
        assert db.execute("SELECT COUNT(*) FROM sessions").fetchone() == (20000,)
        assert db.execute("SELECT token,run,body FROM inbox").fetchall() == [
            (current["token"], current["target"]["run"], current["text"])]
        plan = db.execute("EXPLAIN QUERY PLAN SELECT cursor,status FROM sessions WHERE id=? AND run=?",
                          (20000, "run-1")).fetchone()[3]
        assert "SEARCH" in plan and "PRIMARY KEY" in plan, plan
    print("PASS 20,000 rows, indexed selection, gap, snapshot, pause, contention, crash before/after commit")
    print("PASS exact review, refusal, distinct retry, crash after delivery, one receipt, no replay")

    uncertain = lab("unknown")
    pending = uncertain.ready()
    with uncertain.pause("approve", "admitted", review=pending):
        pass
    assert uncertain.call("show")["admitted"]
    recovered = uncertain.call("resume")
    assert recovered["last"]["outcome"] == "unknown" and not recovered["delivered"]
    assert recovered["page"]["rows"][1]["value"] == "Unknown"
    uncertain.call("act", id=3, error="command")
    uncertain.call("supervise", error="wake")
    uncertain.call("approve", review=pending, error="review")

    fresh = lab("fresh")
    fresh.call("act", pin=initial, id=1, error="stale")
    fresh.idle()
    with fresh.pause("supervise", "prepared") as proc:
        assert not fresh.call("revoke")["enabled"]
        assert proc.wait(timeout=5) == 1 and json.loads(proc.stderr.read())["error"] == "stale"
    assert not fresh.call("show")["pending"]
    fresh.call("observe", error="revoked")

    for point in ("admitted", "delivered"):
        revoked = lab("revoke-" + point)
        review = revoked.ready()
        with revoked.pause("approve", point, review=review):
            revoked.call("show")
            result = revoked.call("revoke")
        assert not result["enabled"] and not result["pending"] and not result["admitted"]
        assert result["last"]["outcome"] == ("accepted" if point == "delivered" else "unknown")
        assert result["delivered"] == int(point == "delivered")

    busy = lab("changed")
    review = busy.ready()
    busy.call("fixture", cursor=2, status=1, replace=True)
    busy.call("approve", review=review, error="target")
    assert not busy.call("show")["delivered"]
    print("PASS unknown without replay, revoke during compute/admission/acceptance, foreign generation and run")

    disabled = lab("no-read", observe=False)
    disabled.call("observe", error="grant")
    denied = lab("no-send", send=False)
    denied.idle()
    denied.call("supervise", error="grant")
    assert not denied.call("show")["pending"]
    altered = lab("changed-module")
    review = altered.ready()
    with altered.db() as db:
        db.execute("UPDATE installation SET module=x'00'")
    altered.call("approve", review=review, error="digest")
    assert not altered.call("show")["delivered"]
    mismatch = lab("mismatch")
    mismatch.ready()
    with mismatch.db() as db:
        saved = json.loads(db.execute("SELECT body FROM installation").fetchone()[0])
        saved["pending"]["target"]["run"] = "other-run"
        db.execute("UPDATE installation SET body=?", (json.dumps(saved).encode(),))
    mismatch.call("show", error="store")
    print("PASS explicit grants, tampered installation and mismatched review target")
    return live.frames


def main():
    if not __debug__:
        raise SystemExit("Run the service trial without Python optimization so all checks execute.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("hgs", type=Path)
    parser.add_argument("--export", type=Path, help="save review snapshots to a new file")
    args = parser.parse_args()
    binary = args.hgs.resolve(strict=True)
    before = digest(binary)
    with tempfile.TemporaryDirectory(prefix="service-trial-") as work:
        root = Path(work)
        module = root / "shift.wasm"
        subprocess.run(["sh", ROOT / "examples/shift-service/build.sh", module], check=True)
        subprocess.run(["node", ROOT / "examples/shift-service/test.mjs", module], check=True)
        start = time.monotonic()
        frames = run(binary, root, module)
        assert not (root / "state").exists() and not (root / ".config").exists()
        assert digest(binary) == before
        if args.export:
            with args.export.open("x", encoding="utf-8") as out:
                json.dump(frames, out, indent=2)
        print(f"PASS {len(frames)} snapshots, elapsed {time.monotonic()-start:.2f} s")
        print("Unchanged host SHA-256", before)


if __name__ == "__main__":
    main()
