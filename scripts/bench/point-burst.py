#!/usr/bin/env python3
"""Stress canonical parsing in a bounded saved-session burst, without Watch."""

import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import runpy
import sqlite3
import sys
import tempfile
import time


HERE = Path(__file__).resolve().parent
scale = runpy.run_path(str(HERE / "watch-scale.py"))
live = runpy.run_path(str(HERE / "live-status.py"))


def published(root, worker, log, targets, previous):
    database = root / "state/listing-metadata/certified/index.sqlite3"
    expected = {p.name: (prompt, live["binding_stamp"](p.stat())) for p, prompt in targets}
    deadline = time.monotonic() + 60
    with contextlib.closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as db:
        while worker.poll() is None and time.monotonic() < deadline:
            sample = scale["last_counter"](log, scale["WORKER_ACCOUNTING"])
            cut = sample and sample["cut"]
            if cut and cut["high_water"] > previous["high_water"]:
                if cut["database"] != previous["database"] or cut["epoch"] != previous["epoch"]:
                    raise RuntimeError("Unexpected index replacement")
                rows = db.execute(f"""SELECT s.source,json_extract(s.seed,'$.record.prompt'),s.stamp
                    FROM snapshots s JOIN meta m ON m.generation=s.generation
                    WHERE m.id=1 AND m.ready=1 AND m.revision=? AND m.generation=?
                    AND s.source IN ({','.join('?' for _ in expected)})""",
                    (cut["high_water"], cut["generation"], *expected)).fetchall()
                if {key: (prompt, json.loads(stamp)) for key, prompt, stamp in rows} == expected:
                    return sample
            time.sleep(.005)
    raise TimeoutError("Missing complete burst in the certified snapshot")


def measure(root, args):
    generator = scale["generator"](HERE.parents[1])
    generator.generate(root, args.saved, 0, with_jobs=False)
    env = dict(generator.environment(root), ZERUS_WATCH_PROFILE="1")
    sources = []
    for i in range(args.keys):
        name = f"codex/project-{i%100:03}/session-{i:05}"
        path = root / "state" / (hashlib.sha256(name.encode()).hexdigest() + ".json")
        record = json.loads(path.read_bytes())
        # Deliberately increase parser work without growing the public seed.
        record["fixture_numbers"] = list(range(args.numbers))
        sources.append((path, record))
    with scale["counted_worker"](args.hgs, env, root, 120) as (worker, log):
        def initial():
            sample = scale["last_counter"](log, scale["WORKER_ACCOUNTING"])
            return sample if sample and sample["cut"] else None

        first = previous = live["wait_for"](initial, [worker], timeout=120)
        times = []
        cpu = live["process_cpu"](worker)
        for i in range(args.bursts):
            targets = []
            for path, record in sources:
                record["updated"] += 1
                record["prompt"] = f"Saved burst {i} for {record['name']}"
                (root / path.name).write_text(json.dumps(record, separators=(",", ":")))
                targets.append((path, record["prompt"]))
            size = sum((root / p.name).stat().st_size for p, _ in targets)
            if size > 16 << 20:
                raise ValueError("Burst exceeds the worker input limit")
            start = time.monotonic()
            for path, _ in targets:
                os.replace(root / path.name, path)
            previous = published(root, worker, log, targets, previous["cut"])
            times.append(round((time.monotonic() - start) * 1000, 1))
        print(json.dumps(dict(platform=sys.platform, saved=args.saved, keys=args.keys,
                              numbers=args.numbers, burst_bytes=size, ms=times,
                              worker_cpu=round(live["process_cpu"](worker) - cpu, 3),
                              progress=live["accounting_delta"](first, previous))), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hgs", type=Path, required=True)
    parser.add_argument("--saved", type=int, default=10000)
    parser.add_argument("--keys", type=int, default=16)
    parser.add_argument("--numbers", type=int, default=12000)
    parser.add_argument("--bursts", type=int, default=6)
    args = parser.parse_args()
    if not (1 <= args.keys <= 32 and args.keys <= args.saved <= 100000
            and 0 <= args.numbers <= 80000 and 1 <= args.bursts <= 100):
        parser.error("Use 1–32 keys, up to 100,000 rows, 0–80,000 numbers per key and 1–100 bursts")
    args.hgs = args.hgs.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir="/private/tmp" if sys.platform == "darwin" else "/tmp") as tmp:
        measure(Path(tmp), args)


if __name__ == "__main__":
    main()
