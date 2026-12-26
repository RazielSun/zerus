#!/usr/bin/env python3
"""Time a real Codex child hook through Watch and the corresponding certified cut."""

import argparse
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile
import time
import uuid


HERE = Path(__file__).resolve().parent
live = runpy.run_path(str(HERE / "live-status.py"))
scale = runpy.run_path(str(HERE / "watch-scale.py"))


def measure(args, fixture, name, child, worker, log):
    env = dict(fixture.env, ZERUS_WATCH_PROFILE="1")
    binding = fixture.binding(name)
    run = binding["run_id"]
    last_seen = binding["subagents"][child]["updated"]
    watch = scale["Watch"](args.hgs, env, fixture.root, 120, private_log=True, max_frames=16)

    def accounting(cut):
        return scale["worker_accounting"](worker, log, cut, 10)

    def position():
        return live["index_position"](fixture, {name: binding}, "busy", accounting,
                                      {run: live["binding_stamp"](fixture.target.stat())})

    def transition(i, stop=False):
        nonlocal last_seen
        start = time.monotonic()
        if stop:
            fixture.send_event(name, "SubagentStop", agent_id=child, last_assistant_message="done")
        else:
            fixture.send_event(name, "PostToolUse" if i % 2 else "PreToolUse", agent_id=child,
                               tool_name="Bash", tool_use_id=f"call-{i // 2}",
                               tool_input={"command": f"echo {i // 2}"})
        if not stop:
            hook_ms.append((time.monotonic() - start) * 1000)
        actual = fixture.binding(name)["subagents"][child]
        tool = "" if stop or i % 2 else "Bash"
        if (actual["updated"] <= last_seen or actual["current_tool"] != tool
                or actual["state"] != ("finished" if stop else "working")
                or bool(actual.get("reply_id")) != stop):
            raise RuntimeError("Unexpected child hook result")
        while time.monotonic() < start + 30:
            frame = watch.next(start + 30)
            if not frame or frame.get("topic") != "catalog":
                continue
            if frame["t"] != "delta" or frame.get("remove"):
                raise RuntimeError("Unexpected catalog replacement")
            for entry in frame["upsert"]:
                if entry["key"] != "run:" + run:
                    continue
                row = entry["row"]
                result = row["subagents"][child]
                if result["updated"] == last_seen:
                    continue
                if (result["updated"] != actual["updated"]
                        or row["subagent_active_count"] != (1 if stop else 2)
                        or any(result.get(key) != actual.get(key)
                               for key in ("current_tool", "state", "detail", "reply_id"))):
                    raise RuntimeError("Watch child differs from the binding")
                delivered = time.monotonic()
                last_seen = result["updated"]
                cut = position()
                return (delivered - start) * 1000, (time.monotonic() - start) * 1000, cut
        raise TimeoutError("Child update did not reach Watch")

    try:
        catalog = watch.first_catalog()
        if catalog["unique_keys"] != args.saved + 1 or catalog["rows"] != args.saved + 1:
            raise RuntimeError("Incomplete initial catalog")
        before = position()
        cpu = live["process_cpu"](worker)
        hook_ms, watch_ms, both_ms = [], [], []
        previous = before
        copies = []
        for i in range(args.events):
            elapsed, both, after = transition(i)
            if after[2]["cloned_rows"] != previous[2]["cloned_rows"]:
                copies.append(i + 1)
            previous = after
            watch_ms.append(elapsed)
            both_ms.append(both)
        seconds = live["process_cpu"](worker) - cpu
        _, _, final = transition(args.events, stop=True)
        print(json.dumps(dict(platform=sys.platform, saved=args.saved, events=args.events,
            hook_ms=live["distribution"](hook_ms),
            watch_ms=live["distribution"](watch_ms), both_ms=live["distribution"](both_ms),
            worker_cpu=round(seconds, 3), copied_at=copies, progress=live["accounting_delta"](before[2], after[2]),
            stop=live["accounting_delta"](after[2], final[2]))))
    finally:
        watch.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hgs", type=Path, required=True)
    parser.add_argument("--saved", type=int, default=10000)
    parser.add_argument("--events", type=int, default=24)
    args = parser.parse_args()
    if not 0 <= args.saved <= 100000 or not 2 <= args.events <= 1000 or args.events % 2:
        parser.error("Use 0–100,000 saved rows and 2–1000 events in pairs")
    args.hgs = args.hgs.resolve(strict=True)
    tempfile.tempdir = "/private/tmp" if sys.platform == "darwin" else "/tmp"
    os.environ["HGS_TEST_BIN"] = str(args.hgs)
    sys.path.insert(0, str(HERE.parents[1] / "tests"))
    import test_pause

    class Fixture(test_pause.Harness):
        # Harness.binding scans every saved file to support arbitrary layouts.
        # This fixture has a single fixed run. Resolve it before adding rows.
        target = None

        def binding(self, name):
            if self.target is None:
                return super().binding(name)
            row = json.loads(self.target.read_bytes())
            if row["name"] != name or row["run_id"] != self.run_id or row.get("rename_shadow"):
                raise RuntimeError("Fixture binding changed identity")
            return row

    fixture = Fixture()
    fixture.setUp()
    try:
        root = fixture.root
        for key in list(fixture.env):
            if key.startswith(("ZERUS_", "XDG_")):
                del fixture.env[key]
        fixture.env.update(CFFIXED_USER_HOME=str(root), TMPDIR=tempfile.tempdir,
                           XDG_RUNTIME_DIR=str(root), TMUX_TMPDIR=str(root))
        name = fixture.start("codex", "child-tools")
        original = fixture.binding(name)
        fixture.run_id = original["run_id"]
        fixture.target = live["binding_file"](root / "state", name, original)
        fixture.send_event(name, "UserPromptSubmit", prompt="fixture")
        for i in range(25):
            child = str(uuid.uuid4())
            fixture.send_event(name, "SubagentStart", agent_id=child, agent_type="worker")
            if i < 23:
                fixture.send_event(name, "SubagentStop", agent_id=child, last_assistant_message="prior")
            else:
                fixture.send_event(name, "PreToolUse", agent_id=child, tool_name="Bash", tool_use_id="warm")
                fixture.send_event(name, "PostToolUse", agent_id=child, tool_name="Bash", tool_use_id="warm")
        if args.saved:
            runpy.run_path(str(HERE / "search-scale.py"))["generate"](
                root, args.saved, 0, with_jobs=False, distinct_transcripts=True)
        scale["disable_worker"](args.hgs, fixture.env, root)
        metadata = root / "state/listing-metadata"
        (metadata / "enabled").unlink(missing_ok=True)
        (metadata / "disabled").unlink()
        env = dict(fixture.env, ZERUS_WATCH_PROFILE="1")
        with scale["counted_worker"](args.hgs, env, root, 120, prepared=True) as (worker, log):
            measure(args, fixture, name, child, worker, log)
    finally:
        fixture.tearDown()


if __name__ == "__main__":
    main()
