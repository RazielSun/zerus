"""Own the lazy Linux listing publisher of one InputTransport fixture."""

from contextlib import suppress
import json
import os
import subprocess
import sys
import time


# The gate blocks detached launches from raw Watch, ls, and pane commands.
# Preserve lazy activation: only exec the ordinary worker once hgs enables
# this private index. Exec keeps the worker as the fixture's direct child.
_LAUNCH = r"""
import os, select, sys
from pathlib import Path

index = Path("listing-metadata")
while not os.path.lexists(index / "disabled"):
    try:
        with (index / "enabled").open("rb") as marker:
            enabled = marker.read(3) == b"1\n"
    except FileNotFoundError:
        enabled = False
    if enabled:
        os.execv(sys.argv[1], [sys.argv[1], "__state", "listing-metadata-worker"])
    if select.select([sys.stdin], [], [], 0.02)[0]:
        break
"""


class ListingWorker:
    WAIT_SECONDS = 5

    def __init__(self, binary, state, env):
        import fcntl

        self.binary, self.state = binary, state
        self.env = dict(env, HGS_STATE_DIR=str(state))
        self.watch_processes = []
        coverage = state / "listing-coverage-v1"
        coverage.mkdir(mode=0o700)
        self.gate_path = coverage / "launch.lock"
        self.gate = os.open(self.gate_path, os.O_CREAT | os.O_EXCL | os.O_RDWR, 0o600)
        try:
            fcntl.flock(self.gate, fcntl.LOCK_EX | fcntl.LOCK_NB)
            worker_env = {key: value for key, value in self.env.items() if not key.startswith("HGS_")}
            for name in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"):
                worker_env.pop(name, None)
            worker_env["HGS_STATE_DIR"] = str(state)
            self.process = subprocess.Popen(
                [sys.executable, "-c", _LAUNCH, binary], cwd=state, env=worker_env,
                stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
        except BaseException:
            os.close(self.gate)
            raise

    def verify_gate(self):
        opened = os.fstat(self.gate)
        named = self.gate_path.stat(follow_symlinks=False)
        if (opened.st_dev, opened.st_ino) != (named.st_dev, named.st_ino):
            raise RuntimeError(f"Fixture listing launch gate changed in {self.state}")

    def settle(self):
        self.verify_gate()
        disabled = subprocess.run(
            [self.binary, "listing-index", "disable", "--json"], env=self.env,
            capture_output=True, text=True, timeout=5, check=True,
        )
        if json.loads(disabled.stdout).get("state") != "disabled":
            raise RuntimeError(f"Fixture listing index did not disable in {self.state}")
        deadline = time.monotonic() + self.WAIT_SECONDS
        self.process.stdin.close()
        for watch in self.watch_processes:
            with suppress(BrokenPipeError):
                watch.stdin.close()
        # A lease probe cannot prove absence of a not-yet-admitted worker.
        # Reap the exact children before removing their state. A live Watch
        # can otherwise initialize listing again as rmtree removes its marker.
        if self.process.wait(timeout=max(0, deadline - time.monotonic())) != 0:
            raise RuntimeError(f"Fixture listing worker failed in {self.state}")
        for watch in self.watch_processes:
            watch.wait(timeout=max(0, deadline - time.monotonic()))
        self.verify_gate()

    def release(self):
        if self.gate is not None:
            try:
                self.process.stdin.close()
            finally:
                os.close(self.gate)
                self.gate = None

    def close(self):
        """Settle a child if fixture setup failed before tearDown could run."""
        if self.gate is not None:
            try:
                self.settle()
            finally:
                self.release()
