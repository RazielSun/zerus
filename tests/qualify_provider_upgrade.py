#!/usr/bin/env python3
"""Offline Unix acceptance with two real hgs executables and a synthetic Codex."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from unittest.mock import patch
import uuid

import test_fork
import test_pause

PROFILES = (("work", ["fixture-one", "fixture-two"]), ("other", ["foreign"]))


# Extend the existing hook and transcript fixture. Record the PID from inside
# the native child on each turn so a replacement agent cannot look continuous.
TURN = r'''
    if line.startswith("turn-"):
        prompt = line.strip()
        context.append(prompt)
        event("UserPromptSubmit", prompt=prompt, require_success=True)
        event("Stop", last_assistant_message="ack", require_success=True)
        with (home / "turns.jsonl").open("a") as out:
            print(json.dumps({"pid":os.getpid(), "sid":sid, "context":context,
                              "run":os.environ["HGS_RUN_ID"]}), file=out)
        continue
'''


class Upgrade(test_fork.Base):
    def hgs(self, *args, **kwargs):
        return super().hgs(*args, cwd=self.project, **kwargs)

    def prepare(self):
        # Retain only the private paths from Harness. Do not pass keys, profile
        # selectors, login hooks, shell config or real tmux variables to hgs.
        self.env = {k: self.env[k] for k in ("HOME", "SHELL", "HGS_CONFIG_DIR", "HGS_STATE_DIR",
                                             "HGS_SELF", "HGS_PEERS", "HGS_TAB", "HGS_TRACKING")}
        # A platform's default Python can predate the hook fixture's tomllib.
        (self.bin / "python3").symlink_to(sys.executable)
        self.env.update(PATH=os.pathsep.join([str(self.bin), "/usr/bin", "/bin"]),
                        TMPDIR=str(self.root), LC_ALL="C", USER="fixture")
        for area in ("STATE", "CONFIG", "DATA", "CACHE"):
            directory = self.root / ("xdg-" + area.lower())
            directory.mkdir()
            self.env["XDG_" + area + "_HOME"] = str(directory)
        for program in ("opencode", "agy", "cursor", "cursor-agent", "grok", "dsh",
                        "hermes", "qwen", "ssh", "curl"):
            self.script(program, "#!/bin/sh\nexit 1\n")
        loop = "for line in sys.stdin:\n"
        self.assertEqual(test_fork.AGENT.count(loop), 1)
        self.script("codex", test_fork.AGENT.replace(loop, loop + TURN, 1))

    def switch(self, binary):
        # A regular-file rename mirrors the update boundary. Existing processes
        # keep their executable and subsequent invocations resolve the new file.
        stage = self.bin / "incoming"
        shutil.copyfile(binary, stage)
        with stage.open("rb") as copy:
            digest = hashlib.file_digest(copy, "sha256").hexdigest()
        stage.chmod(0o700)
        stage.replace(self.bin / "hgs")
        return {"version": self.hgs("--version").strip(), "sha256": digest}

    def inventory(self, current):
        listing = json.loads(self.hgs("account", "ls", "--json"))
        self.assertIn("work", {row["id"] for row in listing["profiles"]})
        if current:
            build = json.loads((test_pause.REPO / "client/src/extensions/provider-adapters.json").read_text())
            expected = {entry["id"]: entry["requires"] for entry in build["adapters"]}
            self.assertEqual(listing["provider_adapters"], {"schema": 1, "adapters": expected})
            scoped = json.loads(self.hgs("account", "ls", "--provider", "codex"))
            self.assertNotIn("provider_adapters", scoped)
        else:
            self.assertNotIn("provider_adapters", listing, "choose a CLI before host inventories")
        for account, wanted in PROFILES:
            catalog = json.loads(self.hgs("account", "model-settings", account))
            self.assertEqual([row["id"] for row in catalog["models"]], wanted)

    def candidate_catalogs(self):
        # A stopped OpenCode service may offer only the matching home cache.
        self.script("opencode", r'''#!/bin/sh
printf '%s\n' "$*" >> "$HOME/opencode-calls"
[ "$#" = 1 ] && [ "$1" = --version ] && echo v2.0.32 && exit 0
exit 9
''')
        cache = self.root / "state/opencode/catalog.json"
        cache.parent.mkdir(parents=True, exist_ok=True)
        snapshot = {"location": str(self.root), "catalog_at": 1792267200,
                    "settings_model": "local/one", "model_options": [
                        {"value": "local/one", "provider": "local"},
                        {"value": "local/one", "provider": "local"},
                        {"value": "wrong/two", "provider": "local"}]}

        def opencode():
            cache.write_text(json.dumps(snapshot))
            profiles = json.loads(self.hgs("account", "ls"))["profiles"]
            return next(row for row in profiles if row["id"] == "native-opencode")

        row = opencode()
        self.assertEqual(row["model_catalog_source"], "cache")
        self.assertEqual(row["catalog_at"], snapshot["catalog_at"])
        self.assertEqual([model["value"] for model in row["model_options"]], ["local/one"])
        snapshot["location"] = str(self.project)
        self.assertEqual(opencode()["model_options"], [])
        self.assertEqual(set((self.root / "opencode-calls").read_text().splitlines()), {"--version"})

        # Prime the real machine cache through the registered native reader.
        self.script("agy", r'''#!/bin/sh
printf '%s\n' "$*" >> "$HOME/agy-calls"
[ "$#" = 1 ] && [ "$1" = models ] && [ ! -f "$HOME/offline" ] || exit 9
printf 'fixture-high\tFixture (High)\nfixture-low\tFixture (Low)\n'
''')
        # Inspect the read-only catalog separately from permission to launch.
        self.assertEqual(json.loads(self.hgs("preview", "agy", "status"))["preview"], "off")

        def agy():
            return json.loads(self.hgs("account", "model-settings", "native-agy"))

        fresh = agy()
        self.assertEqual(fresh["model_catalog_source"], "agy")
        self.assertEqual(fresh["models"][0]["effort_options"], ["low", "high"])
        cached = agy()
        self.assertEqual(cached["model_catalog_source"], "cache")
        self.assertEqual(cached["catalog_at"], fresh["catalog_at"])
        self.assertFalse(cached["catalog_stale"])
        self.assertEqual((self.root / "agy-calls").read_text().splitlines(), ["models"])
        path = self.root / "cfg/account-status/agy-models.json"
        path.write_text(json.dumps({**json.loads(path.read_text()), "cached_at": 1}))
        (self.root / "offline").touch()
        stale = agy()
        self.assertTrue(stale["catalog_stale"])
        self.assertEqual(stale["catalog_at"], 1)
        self.assertEqual(stale["models"], fresh["models"])
        self.assertEqual((self.root / "agy-calls").read_text().splitlines(), ["models", "models"])
        self.assertEqual(json.loads(self.hgs("preview", "agy", "status"))["preview"], "off")

    def turn(self, name, prompts):
        prompt = "turn-" + uuid.uuid4().hex
        prompts.append(prompt)
        receipt = self.root / "turns.jsonl"

        def replies():
            return receipt.read_text().splitlines() if receipt.exists() else []

        subprocess.run([self.bin / "tmux", "send-keys", prompt, "Enter"],
                       env=self.env, check=True, timeout=5)
        self.wait(lambda: len(replies()) == len(prompts))
        latest = json.loads(replies()[-1])
        self.assertEqual(latest["context"], prompts)
        record = self.binding(name)
        self.assertEqual(latest["run"], record["run_id"])
        self.assertEqual(latest["sid"], record["conversation_id"])
        transcript = Path(record["transcript"])
        self.assertTrue(transcript.is_relative_to(self.root))
        self.assertEqual(json.loads(transcript.read_text())["context"], prompts)
        detail = json.loads(self.hgs("inspect", name))
        self.assertEqual(detail["run_id"], record["run_id"])
        events = [row["detail"] for row in detail["events"] if row["type"] == "UserPromptSubmit"]
        self.assertEqual(events, prompts)
        return latest["pid"]

    def exercise(self, legacy, candidate):
        old = self.switch(legacy)
        for account, choices in PROFILES:
            self.hgs("account", "add", account, "--provider", "codex")
            home = self.root / "cfg/accounts" / account
            (home / "models_cache.json").write_text(json.dumps({"models": [
                {"slug": model, "visibility": "list",
                 "supported_reasoning_levels": [{"effort": "low"}, {"effort": "xhigh"}]}
                for model in choices]}))
        self.inventory(False)
        self.hgs("account", "model-defaults", "work", "--model", "fixture-one", "--effort", "xhigh")
        name = self.start("codex", "upgrade", "--new", "--account", "work")
        before = self.binding(name)
        prompts = []
        pid = self.turn(name, prompts)
        new = self.switch(candidate)
        self.inventory(True)
        self.candidate_catalogs()
        self.assertEqual(self.turn(name, prompts), pid)
        live = self.binding(name)
        self.assertEqual(live["run_id"], before["run_id"])
        self.assertEqual(live["supervisor"]["pid"], before["supervisor"]["pid"])
        # Changed account and model defaults must apply to future sessions only.
        self.hgs("account", "default", "other")
        self.hgs("account", "model-defaults", "work", "--model", "fixture-two", "--effort", "low")
        catalog = json.loads(self.hgs("account", "ls", "--provider", "codex"))
        self.assertEqual(catalog["defaults"]["codex"], "other")
        work = next(item for item in catalog["profiles"] if item["id"] == "work")
        self.assertEqual(work["model_defaults"], {"model": "fixture-two", "effort": "low"})
        self.hgs("pause", name)
        self.resume(name)
        resumed = self.binding(name)
        self.assertNotEqual(resumed["run_id"], before["run_id"])
        self.turn(name, prompts)
        for field in ("session_id", "account_id", "agent_home", "conversation_id", "transcript"):
            self.assertTrue(before[field])
            self.assertEqual(live[field], before[field])
            self.assertEqual(resumed[field], before[field])
        self.assertEqual(before["account_id"], "work")
        self.assertEqual(before["agent_home"], str(self.root / "cfg/accounts/work"))
        rows = [json.loads(line) for line in (self.root / "argv.jsonl").read_text().splitlines()]
        self.assertEqual(len(rows), 2)
        for row in rows:
            self.assertEqual(row["codex_home"], before["agent_home"])
            self.assertIn("fixture-one", row["argv"])
            self.assertIn('model_reasoning_effort="xhigh"', row["argv"])
            self.assertNotIn("fixture-two", row["argv"])
        argv = rows[-1]["argv"]
        self.assertEqual(argv[argv.index("resume") + 1], before["conversation_id"])
        self.hgs("pause", name)
        return {"legacy": old, "candidate": new, "inventory": ["missing", "matches-build"],
                "provider": "synthetic-codex", "turns": len(prompts),
                "catalogs": ["codex-profiles", "agy-stale-cache", "opencode-home-only"],
                "liveProcessPreserved": True, "resumedSameConversation": True,
                "resumedOriginalAccountAndModel": True, "historyPreserved": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--legacy", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    args = parser.parse_args()
    if not test_pause.TMUX or os.name != "posix":
        parser.error("requires Unix and tmux")
    for path in (args.legacy, args.candidate):
        if not path.is_absolute() or not path.is_file() or not os.access(path, os.X_OK):
            parser.error("supply trusted absolute executable paths")
    if args.legacy.samefile(args.candidate):
        parser.error("supply distinct CLI generations")
    fixture = Upgrade()
    # Keep the Unix socket short, even on macOS with a long TMPDIR.
    with patch.object(tempfile, "tempdir", os.path.realpath("/tmp")):
        fixture.setUp()
    try:
        fixture.prepare()
        with patch.object(test_pause, "HGS", fixture.bin / "hgs"):
            result = fixture.exercise(args.legacy, args.candidate)
    finally:
        with patch.object(test_pause, "HGS", args.candidate):
            fixture.tearDown()
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
