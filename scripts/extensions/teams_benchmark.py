"""Replay the Teams fixture through public package commands in a disposable home."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid


ROOT = Path(__file__).resolve().parents[2]


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


class Trial:
    def __init__(self, hgs, desktop, home):
        self.home = home
        self.hgs = hgs
        self.calls = 0
        self.revision = 0
        helper = ("Applications/hgs-tray.app/Contents/MacOS/hgs-tray"
                  if sys.platform == "darwin" else ".local/bin/hgs-tray")
        dest = home / helper
        dest.parent.mkdir(parents=True)
        dest.symlink_to(desktop)
        self.env = dict(HOME=str(home), USERPROFILE=str(home), PATH="/usr/bin:/bin",
                        HGS_STATE_DIR=str(home / "state"), HGS_CONFIG_DIR=str(home / "config"),
                        XDG_DATA_HOME=str(home / "data"), HGS_SELF="sample", HGS_PEERS="")

    def cli(self, *args, data=None):
        self.calls += 1
        p = subprocess.run([self.hgs, "extension", *args], cwd=self.home, env=self.env,
                           input=json.dumps(data).encode(), capture_output=True, timeout=30)
        result = json.loads(p.stderr if p.returncode else p.stdout)
        require(p.returncode == 0 and not result.get("error"),
                f"Unexpected outcome at call {self.calls} ({args[0]}, exit {p.returncode})")
        return result

    def install(self, name, policy):
        draft = self.cli("draft", "-", data=self.cli("create", name, "workflow"))
        draft["contributes"][0]["workflow"] = policy
        manifest = self.cli("compose", "-", data=draft)
        preview = self.cli("dev", "-", data=manifest)
        require(preview["compatible"], "Incompatible workflow")
        digest = preview["digest"]
        path = self.home / (name + ".json")
        path.write_text(json.dumps(manifest), encoding="utf-8")
        added = self.cli("install", path.name, name, "--digest", digest, "--revision",
                         str(self.revision))
        require(not next(p["enabled"] for p in added["packages"] if p["id"] == name),
                "Install must remain disabled")
        active = self.cli("enable", name, "--digest", digest, "--revision", str(added["revision"]))
        self.revision = active["revision"]
        return dict(api="board.tasks/1", id=name, digest=digest)

    def run(self, pins, policy, case):
        task = case["task"]
        trace = []
        token = None

        def board(action, **fields):
            envelope = dict(pins, packageRevision=self.revision, action=action)
            if token:
                envelope["token"] = token
            return self.cli("board", "-", data={**envelope, **fields})

        def row():
            return next(t for t in board("list")["tasks"] if t["task"] == task)

        def change(action, **fields):
            page = board("list")
            req = dict(revision=page["revision"], requestId=str(uuid.uuid4()))
            if action not in ("protect", "grant"):
                req["task"] = task
                if action != "create":
                    before = next(t for t in page["tasks"] if t["task"] == task)
                    req.update(stage=before["stage"], attempt=before["attempt"])
            if action in ("return", "submit"):
                req["note"] = "Review the handoff"
            result = board(action, **req, **fields)
            if action in ("protect", "grant"):
                return result["credential"]
            receipt = result["receipt"]
            require(board("receipt", requestId=req["requestId"])["receipt"] == receipt,
                    "Receipt changed after reopen")
            trace.append({key: receipt[key] for key in ("action", "stageName", "attempt",
                          "round", "nextStage", "nextRound", "escalated")})

        require(board("list")["workflow"] == policy, "Different workflow on board")
        lead = token = change("protect")["token"]
        member = change("grant", role="member")
        change("create", title="Review a release", assignee="Author", memberId=member["memberId"],
               stages=[stage["id"] for stage in policy["stages"]])
        for step in case["steps"]:
            require(row()["round"] == step["round"], "Wrong round")
            for stage in range(row()["stage"], len(policy["stages"]) + 1):
                token = member["token"]
                change("start")
                change("submit")
                token = lead
                passed = stage < len(policy["stages"]) or step["verdict"] == "pass"
                change("accept" if passed else "return")
            item = row()
            destination = ("lead" if item["escalated"] else "accepted"
                           if item["status"] == "accepted" else item["stages"][item["stage"] - 1])
            require(destination == step["expect"] and item["round"] == step["nextRound"],
                    "Unexpected review destination")
        sync = board("sync", after=0)
        require(len(sync["events"]) == len(trace) and sync["tasks"] == [item],
                "Committed history diverged from task")
        return dict(package=pins["id"], digest=pins["digest"], task=task, trace=trace,
                    destination=destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hgs", type=Path, required=True)
    parser.add_argument("--desktop", type=Path, required=True, help="Zerus desktop executable")
    args = parser.parse_args()
    if sys.platform not in ("linux", "darwin"):
        parser.error("Use a Linux or macOS build")
    hgs, desktop = (p.resolve(strict=True) for p in (args.hgs, args.desktop))
    require(hgs.is_file() and desktop.is_file(), "Expected two executables")
    fixture = json.loads((ROOT / "examples/extensions/teams-benchmark.json").read_bytes())
    require(fixture["schema"] == 1 and len(fixture["cases"]) == 2, "Unexpected benchmark")
    policy = fixture["workflow"]
    # Same stage IDs. A second publisher sends a rejection back to verification.
    alternate = json.loads(json.dumps(policy))
    alternate["stages"][-1]["onReturn"] = "verify"
    runs = []
    calls = 0
    for case in fixture["cases"]:
        with tempfile.TemporaryDirectory(prefix="board-trial-") as root:
            trial = Trial(hgs, desktop, Path(root).resolve())
            board = trial.install("spruce.delivery", policy)
            other = trial.install("loom.delivery", alternate)
            runs.append(trial.run(board, policy, case))
            first = dict(case["steps"][0], expect="verify")
            runs.append(trial.run(other, alternate, dict(task=case["task"], steps=[first])))
            calls += trial.calls
    print(json.dumps(dict(schema=1, calls=calls, runs=runs), indent=2))


if __name__ == "__main__":
    main()
