"""Compare package rules and an independent scheduling program on disposable installations of the public SDK.

Run from a trusted checkout. The critical-path example runs as an ordinary
local author program, outside Zerus. Its input is a plan projection, never a
credential. No package can run this program or grant itself board access.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid

from teams_benchmark import Trial, require

PLANNER = Path(__file__).resolve().parents[2] / "examples/extensions/critical_path.py"


def fresh():
    return str(uuid.uuid4())


class Installation:
    def __init__(self, trial, mode):
        self.trial = trial
        self.mode = mode
        key = f"{mode}.studio"
        self.manifest = trial.cli("create", key, "studio")
        spec = self.manifest["contributes"][0]
        if mode == "lifo":
            spec["engine"]["strategy"] = mode
            spec["engine"]["views"].reverse()
            spec["workflow"]["stages"][1]["onReturn"] = "verify"
        if mode == "priority":
            spec["engine"]["strategy"] = "priority:chain,review,rework"
        if mode == "critical":
            spec["engine"]["views"] = spec["engine"]["views"][1:]
            spec["engine"]["views"][0]["title"] = "Critical path"
        self.manifest = trial.cli("compose", "-", data=trial.cli("draft", "-", data=self.manifest))
        self.pin = dict(id=key, api="board.tasks/1")
        self.install()
        self.tokens = {}
        self.ids = {}
        self.rev = 0
        self.failures = []
        self.evidence = {}

    def install(self):
        trial, key = self.trial, self.pin["id"]
        path = trial.home / (key + ".json")
        path.write_text(json.dumps(self.manifest), encoding="utf-8")
        preview = trial.cli("dev", "-", data=self.manifest)
        require(preview["compatible"], "Host version")
        digest = preview["digest"]
        args = ["install", path.name] if "digest" not in self.pin else ["update", path.name]
        args += [key, "--digest", digest, "--revision", str(trial.revision)]
        if "digest" in self.pin:
            args += ["--current", self.pin["digest"]]
        reply = trial.cli(*args)
        require(not next(p["enabled"] for p in reply["packages"] if p["id"] == key),
                "Activation requires its own decision")
        trial.revision = reply["revision"]
        self.pin["digest"] = digest
        self.switch("enable")

    def switch(self, action):
        reply = self.trial.cli(action, self.pin["id"], "--digest", self.pin["digest"],
                               "--revision", str(self.trial.revision))
        self.trial.revision = reply["revision"]

    def call(self, action, actor="lead", *, error=None, **fields):
        data = dict(self.pin, packageRevision=self.trial.revision, action=action)
        if actor in self.tokens:
            data["token"] = self.tokens[actor]
        if action in ("protect", "grant", "engine", "revoke"):
            data.update(revision=self.rev, requestId=fresh())
        data.update(fields)
        if error:
            trial = self.trial
            trial.calls += 1
            reply = subprocess.run([trial.hgs, "extension", "board", "-"], cwd=trial.home,
                                   env=trial.env, input=json.dumps(data).encode(), timeout=30,
                                   capture_output=True)
            reason = json.loads(reply.stderr).get("error") if reply.returncode else "accepted"
            require(reason == error, f"Expected {error}, saw {reason} at {trial.calls}")
            self.failures.append(dict(op=fields.get("engine", {}).get("op", action), result=error))
            return None
        result = self.trial.cli("board", "-", data=data)
        self.rev = result["revision"]
        return result

    def change(self, op, actor="lead", *, error=None, **fields):
        return self.call("engine", actor, error=error, engine=dict(op=op, **fields))

    def grant(self, name, roles):
        grant = self.call("grant", role="member")["credential"]
        self.tokens[name] = grant["token"]
        self.ids[name] = grant["memberId"]
        self.change("staff", memberId=self.ids[name], roles=roles)

    def task(self, task):
        return next(t for t in self.call("plan")["plan"]["tasks"] if t["id"] == task)

    def submit(self, name, task, attempt):
        self.change("start", name, task=task, attempt=attempt)
        self.change("submit", name, task=task, attempt=attempt, note="Reviewed evidence")

    def prepare(self):
        self.change("tick", error="permissions")
        self.tokens["lead"] = self.call("protect")["credential"]["token"]
        self.grant("writer", ["developer", "reviewer"])
        for task, deps in [("first", []), ("critical", []), ("child", ["critical"]), ("last", [])]:
            self.change("create", task=task, title=task.title(), dependsOn=deps)
        self.change("edit", task="critical", dependsOn=["child"], error="conflict")
        self.change("assign", task="child", memberId=self.ids["writer"], error="conflict")
        plan = self.call("plan")
        self.evidence["views"] = [v["kind"] for v in plan["engine"]["views"]]
        if self.mode == "critical":
            proposal = json.loads(subprocess.check_output(
                [sys.executable, "-I", "-B", str(PLANNER)],
                input=json.dumps(plan, separators=(",", ":")).encode(), timeout=10,
                cwd=self.trial.home, env=self.trial.env))
            require(proposal == dict(op="assign", task="critical", memberId=self.ids["writer"]),
                    "Unexpected independent assignment")
            decision = self.call("engine", engine=proposal, epoch=plan["epoch"])
        else:
            decision = self.change("tick")
        assignment, = decision["receipt"]["assignments"]
        selected = assignment["task"]
        self.evidence["first"] = selected
        require(selected == dict(fifo="first", lifo="last", priority="critical", critical="critical")[self.mode], "Order")
        self.change("assign", task="critical" if selected != "critical" else "first",
                    memberId=self.ids["writer"], error="conflict")
        self.submit("writer", selected, 1)
        self.change("accept", "writer", task=selected, attempt=1, error="permissions")
        self.change("accept", task=selected, attempt=1)
        self.change("assign", task=selected, memberId=self.ids["writer"], error="permissions")
        self.change("tick")
        require(self.task(selected)["status"] == "vacant", "Only the author was available")
        self.evidence["vacancy"] = True
        self.grant("reviewer", ["reviewer"])
        self.change("assign", task=selected, memberId=self.ids["reviewer"])
        self.change("start", "reviewer", task=selected, attempt=1, error="stale")
        self.submit("reviewer", selected, 2)
        event = self.change("return", task=selected, attempt=2, note="Change requested")["receipt"]
        require(self.call("receipt", requestId=event["requestId"])["receipt"] == event, "Reopen")
        row = self.task(selected)
        self.evidence["afterReturn"] = row["stage"]
        require(row["round"] == 2 and row["stage"] == (2 if self.mode == "lifo" else 1), "Routing")
        self.evidence["refusals"] = self.failures

    def finish(self):
        # A long chain waits for both inputs. A second worker enables parallel handoffs.
        for task in self.call("plan")["plan"]["tasks"]:
            self.change("cancel", task=task["id"])
        self.change("archive")
        self.change("create", task="first", title="Reuse", dependsOn=[], error="conflict")
        self.grant("peer", ["developer", "reviewer"])
        for task, deps in [("one", []), ("two", []), ("join", ["one"])]:
            self.change("create", task=task, title=task.title(), dependsOn=deps)
        self.change("edit", task="join", dependsOn=["one", "two"])
        parallel = self.change("tick")["receipt"]["assignments"]
        require(len(parallel) == 2 and {a["task"] for a in parallel} == {"one", "two"}, "Fork")
        for task, name in [("one", "writer"), ("two", "peer")]:
            self.submit(name, task, 1)
            self.change("accept", task=task, attempt=1)
            self.change("assign", task=task, memberId=self.ids["reviewer"])
            self.submit("reviewer", task, 2)
            self.change("accept", task=task, attempt=2)
            state = "blocked" if task == "one" else "ready"
            require(self.task("join")["status"] == state, "Join")
        self.change("tick")
        self.submit("writer", "join", 1)
        self.change("accept", task="join", attempt=1)
        self.change("assign", task="join", memberId=self.ids["reviewer"])
        self.submit("reviewer", "join", 2)
        self.change("schedule", enabled=True)
        self.switch("disable")
        self.call("plan", error="permissions")
        self.switch("enable")
        require(not self.call("plan")["scheduled"], "Never inherit scheduling consent")
        self.manifest["version"] = "1.1.0"
        self.manifest["contributes"][0]["workflow"]["stages"][1]["onReturn"] = "verify"
        self.install()
        result = self.change("return", task="join", attempt=2, note="Revise after upgrade")
        require(result["workflow"]["stages"][1]["onReturn"] == "verify" and
                self.task("join")["stage"] == 1, "An update redirected unfinished work")
        self.change("assign", task="join", memberId=self.ids["peer"])
        self.submit("peer", "join", 3)
        self.change("accept", task="join", attempt=3)
        for previous in ("writer", "peer"):
            self.change("assign", task="join", memberId=self.ids[previous], error="permissions")
        self.change("assign", task="join", memberId=self.ids["reviewer"])
        self.submit("reviewer", "join", 4)
        self.change("accept", task="join", attempt=4)
        require(all(t["status"] == "accepted" for t in self.call("plan")["plan"]["tasks"]), "Result")
        self.evidence.update(parallel=len(parallel), join="accepted", previousAuthorsExcluded=2,
                             preservedAfterUpdate=True)

    def journal(self):
        after, events, pages, resume = 0, [], 0, {}
        while True:
            batch = self.call("journal", after=after, **resume)
            events.extend(e["revision"] for e in batch["events"])
            pages += 1
            require(batch["next"] > after and len(batch["events"]) <= 20, "Journal cursor")
            after = batch["next"]
            if after == batch["revision"]:
                break
            resume = dict(epoch=batch["epoch"])
        require(sorted(set(events)) == events, "Repeated event")
        self.evidence.update(events=len(events), pages=pages, revision=after)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hgs", type=Path, required=True)
    parser.add_argument("--desktop", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="studio-benchmark-") as root:
        trial = Trial(args.hgs.expanduser().resolve(strict=True),
                      args.desktop.expanduser().resolve(strict=True), Path(root).resolve())
        require(trial.cli("board", "--describe")["teamEngine"]["api"] == "team.engine/1", "SDK")
        installs = [Installation(trial, mode) for mode in ("fifo", "lifo", "priority", "critical")]
        for instance in installs:
            instance.prepare()
        installs[0].finish()
        for instance in installs:
            instance.journal()
        require(installs[1].task("last")["stage"] == 2, "Unrelated installation changed")
        print(json.dumps(dict(schema=1, calls=trial.calls,
                              results={i.mode:i.evidence for i in installs}), indent=2))


if __name__ == "__main__":
    main()
