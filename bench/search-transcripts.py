#!/usr/bin/env python3
"""Measure bounded live Codex scans on Linux/macOS, using only private fixtures."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import tempfile
import time


def contents(metadata):
    usage = dict(total_tokens=19238, output_tokens=2689, input_tokens=18122)
    token = dict(type="token_count", info=dict(last_token_usage=usage, total_token_usage=usage),
                 rate_limits=[dict(name="example", limit=12, window=123)] * 3)
    output = dict(type="function_call_output", output="some text output with details and a newline\n" * 190)
    for n in range(220):
        message = dict(type="agent_message", id=f"id-{n}",
                       message="Public sample " + ("test result" if n % 33 == 0 else "ordinary"))
        for kind, payload, repeat in [
            ("event_msg", token, 240 if metadata else 2),
            ("response_item", output, 1 if metadata else 12),
            ("event_msg", message, 1),
        ]:
            yield (json.dumps(dict(timestamp=n + 1, type=kind, payload=payload)) + "\n").encode() * repeat


def measure(binary, env, indexed):
    flags = ["--indexed"] if indexed else []
    start = time.monotonic()
    usage = resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime
    reply = subprocess.run([binary, "__state", "search", *flags, "--query", "test result", "--limit", "50"],
                           env=env, capture_output=True, check=True, timeout=25)
    elapsed = (time.monotonic() - start) * 1000
    cpu = (resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime - usage) * 1000
    data = json.loads(reply.stdout)
    if indexed:
        data = data["fallback"]
    hits = sorted(hit["message_id"] for hit in data["results"])
    if hits != sorted([f"id-{n}" for n in range(0, 220, 33)] * 3) or data["truncated"]:
        raise RuntimeError("Unexpected search coverage")
    return elapsed, cpu, data["discovery"].get("skipped_parse_bytes", 0)


def benchmark(home, args, metadata):
    state = home / "state"
    state.mkdir(mode=0o700)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("HGS_", "ZERUS_CLIENT_")) and k not in ("TMUX", "TMUX_PANE")}
    env.update(HOME=str(home), HGS_STATE_DIR=str(state), HGS_CONFIG_DIR=str(home / "cfg"),
               HGS_SELF="fixture", HGS_PEERS="")
    paths = []
    for i in range(3):
        name = f"codex/example/t{i}"
        conversation = f"conversation-{i}"
        path = home / (conversation + ".jsonl")
        paths.append(path)
        path.touch()
        record = dict(version=1, name=name, run_id=f"run-{i}", conversation_id=conversation,
                      agent="codex", cwd=str(home), transcript=str(path))
        (state / (hashlib.sha256(name.encode()).hexdigest() + ".json")).write_text(json.dumps(record))
    index = state / "content-search-v1"
    index.mkdir(mode=0o700)
    if not args.cold:
        # Prepare just the bindings. Keep the same three files for the growth.
        subprocess.run([args.binaries[0], "__state", "content-search-worker"], env=env,
                       check=True, timeout=30, capture_output=True)
    with (index / "launch.lock").open("a+b") as lock:
        os.fchmod(lock.fileno(), 0o600)
        fcntl.flock(lock, fcntl.LOCK_EX)
        for path in paths:
            with path.open("ab") as stream:
                stream.writelines(contents(metadata))
        samples = {binary: [] for binary in args.binaries}
        for n in range(args.repeats):
            for binary in args.binaries[::(-1 if n % 2 else 1)]:
                samples[binary].append(measure(binary, env, args.indexed))
        for binary, times in samples.items():
            elapsed, cpu, skipped = zip(*times)
            if args.indexed and len(times) > 1:
                # Keep the first map-building pass separate from reuse.
                elapsed, cpu, skipped = elapsed[1:], cpu[1:], skipped[1:]
            result = dict(binary=str(binary), wall_ms=round(statistics.median(elapsed), 1),
                          user_ms=round(statistics.median(cpu), 1), hits=21)
            result.update(mib=round(sum(p.stat().st_size for p in paths) / 1048576, 1),
                          shape="metadata" if metadata else "tool output", cold=args.cold)
            if args.indexed:
                result.update(first_ms=round(times[0][0], 1),
                              skipped_mib=round(statistics.median(skipped) / 1048576, 1))
            print(json.dumps(result), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", type=lambda name: Path(name).resolve(strict=True), nargs="+")
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--cold", action="store_true", help="Hold launch without preparing the catalog")
    parser.add_argument("--indexed", action="store_true", help="Measure the indexed query with fresh fallback")
    options = parser.parse_args()
    if options.repeats < 1:
        parser.error("--repeats must be positive")
    for many_small_records in (False, True):
        with tempfile.TemporaryDirectory(prefix="search-transcripts-") as directory:
            benchmark(Path(directory).resolve(), options, many_small_records)
