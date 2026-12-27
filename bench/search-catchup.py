#!/usr/bin/env python3
"""Compare Linux search worker I/O on a cold catalog or during binding changes."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
import uuid


def binding(root, n, archived):
    name = f"codex/example/session-{n}"
    conversation = str(uuid.UUID(int=n + 1))
    transcript = root / (conversation + ".jsonl")
    transcript.touch()
    record = dict(version=1, name=name, agent="codex", run_id=f"run-{n}",
                  conversation_id=conversation, transcript=str(transcript), updated=n)
    if archived:
        record.update(archive_id=conversation, archived_at=n)
        path = root / "state" / "archives" / (conversation + ".json")
    else:
        path = root / "state" / (hashlib.sha256(name.encode()).hexdigest() + ".json")
    path.write_text(json.dumps(record))
    return path, transcript


def worker_io(worker):
    # Keep the exited worker available for /proc accounting until wait().
    os.waitid(os.P_PID, worker.pid, os.WEXITED | os.WNOWAIT)
    return {k: int(v) for k, v in (line.split(":") for line in
            Path("/proc", str(worker.pid), "io").read_text().splitlines())}


def cold_catalog(command, env, root, args):
    index = root / "state" / "content-search-v1"
    database = index / "index.sqlite3"
    if args.init_with:
        # Exercise an existing schema without including setup in worker I/O.
        subprocess.run([args.init_with.resolve(), *command[1:]], env=env, check=True, timeout=130)
        if json.loads((index / "worker.json").read_text())["state"] != "complete":
            raise RuntimeError("Initial empty catalog did not finish")
    count = args.archives + args.current
    single = args.cold == "single"
    for n in range(1, count + 1):
        _, history = binding(root, n, n <= args.archives)
        if single:
            event = dict(timestamp=n, type="event_msg", payload=dict(
                type="agent_message", id="result", message=f"Public result {n}"))
            history.write_text(json.dumps(event) + "\n")
    for phase in ("cold", "unchanged"):
        start = time.monotonic()
        with subprocess.Popen(command, env=env) as worker:
            io = worker_io(worker)
        elapsed = time.monotonic() - start
        if worker.returncode or json.loads((index / "worker.json").read_text())["state"] != "complete":
            raise RuntimeError(f"Worker did not finish the {phase} pass")
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as db:
            coverage = db.execute(
                "SELECT sources,messages,pending,unavailable FROM totals WHERE id=1").fetchone()
            if coverage != (count, count if single else 0, 0, 0):
                raise RuntimeError(f"Unexpected {phase} coverage {coverage}")
            queue = db.execute("SELECT paths,pending,fallback FROM catalog_totals WHERE id=1").fetchone()
            if queue != (count, 0, args.current):
                raise RuntimeError(f"Unexpected {phase} queue {queue}")
        print(command[0], phase, coverage[:2], f"{elapsed:.3f}s",
              f"database {database.stat().st_size/2**20:.2f} MiB",
              {key: round(io[key] / 2**20, 2) for key in
               ("rchar", "wchar", "read_bytes", "write_bytes", "cancelled_write_bytes")},
              flush=True)


def measure(binary, root, args):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("HGS_", "ZERUS_CLIENT_")) and k not in ("TMUX", "TMUX_PANE")}
    state = root / "state"
    (state / "archives").mkdir(mode=0o700, parents=True)
    env.update(HOME=str(root), HGS_STATE_DIR=str(state), HGS_CONFIG_DIR=str(root / "config"))
    command = [binary, "__state", "content-search-worker"]
    if args.cold:
        return cold_catalog(command, env, root, args)
    hot, _ = binding(root, 0, False)
    for n in range(1, args.archives + 1):
        binding(root, n, True)
    # Measure only the incremental campaign on an already prepared catalog.
    subprocess.run(command, env=env, check=True, timeout=130)
    index = state / "content-search-v1"
    report = index / "worker.json"
    if json.loads(report.read_text())["state"] != "complete":
        raise RuntimeError("Initial discovery did not finish")
    for n in range(8):
        _, transcript = binding(root, args.archives + n + 1, False)
        with transcript.open("w") as out:
            for m in range(args.messages):
                for _ in range(5):
                    print(json.dumps(dict(type="event_msg", payload=dict(
                        type="token_count", info="x" * 256))), file=out)
                print(json.dumps(dict(timestamp=m * 8 + n + 1, type="event_msg", payload=dict(
                    type="agent_message", id=f"answer-{m}", message=f"Public result {m} for {n}"))),
                    file=out)
    record = json.loads(hot.read_text())
    with closing(sqlite3.connect((index / "index.sqlite3").as_uri() + "?mode=ro", uri=True)) as db:
        def messages():
            return db.execute("SELECT messages FROM totals WHERE id=1").fetchone()[0]

        updates = 0
        start = time.monotonic()
        with subprocess.Popen(command, env=env) as worker:
            while time.monotonic() - start < args.seconds:
                if os.waitid(os.P_PID, worker.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT):
                    break
                updates += 1
                record["updated"] = updates
                temporary = root / "staging"
                temporary.write_text(json.dumps(record))
                temporary.replace(hot)
                time.sleep(0.02)
            during = messages()
            io = worker_io(worker)
            elapsed = time.monotonic() - start
        total = messages()
        if (worker.returncode or total != args.messages * 8
                or json.loads(report.read_text())["state"] != "complete"):
            raise RuntimeError(f"Worker did not drain the queue, found {total} messages")
        print(binary, f"{updates} updates, {during}/{total} messages during churn, "
              f"{elapsed:.3f}s total, {io['rchar']/2**20:.1f} MiB read, "
              f"{io['wchar']/2**20:.1f} MiB written", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", type=Path, nargs="+")
    parser.add_argument("--archives", type=int, default=1200)
    parser.add_argument("--cold", choices=("empty", "single"),
                        help="Measure the first and unchanged passes over a synthetic catalog")
    parser.add_argument("--current", type=int, default=0,
                        help="Add current sessions to a --cold catalog")
    parser.add_argument("--init-with", type=Path,
                        help="Initialize an empty --cold catalog with this older CLI first")
    parser.add_argument("--messages", type=int, default=512)
    parser.add_argument("--seconds", type=float, default=5)
    options = parser.parse_args()
    if not options.cold and (options.current or options.init_with):
        parser.error("--current and --init-with require --cold")
    if not (0 <= options.seconds <= 60 and 0 <= options.archives <= 50000
            and 0 <= options.current <= 50000 - options.archives
            and 1 <= options.messages <= 4096):
        parser.error("Use 0..60 seconds, 0..50000 total sessions and 1..4096 messages")
    for executable in options.binaries:
        with tempfile.TemporaryDirectory() as scratch:
            measure(executable.resolve(), Path(scratch).resolve(), options)
