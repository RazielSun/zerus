"""Black-box checks for the author planner. No installed CLI or board needed."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
PLANNER = ROOT / "examples/extensions/critical_path.py"
STUDIO = json.loads((ROOT / "crates/extension-contract/examples/studio.json").read_bytes())
POLICY = STUDIO["contributes"][0]


def member(index):
    return f"10000000-0000-4000-8000-{index:012d}"


def task(key, deps=(), **fields):
    row = dict(id=key, title="Example", status="blocked" if deps else "ready",
               dependsOn=list(deps), workflow=POLICY["workflow"], roles=POLICY["engine"]["roles"],
               role="developer", stage=1, attempt=0, round=1, implementers=[])
    row.update(fields)
    return row


def reply(tasks, roles=("developer",)):
    members = [dict(memberId=member(i), roles=r.split()) for i, r in enumerate(roles)]
    return dict(apiVersion=1, kind="zerus-board", api="board.tasks/1", action="plan",
                id=STUDIO["id"], digest="e"*64, packageRevision=2, protected=True,
                actor=member(99), role="lead", epoch="a"*64, revision=120, scheduled=False,
                workflow=POLICY["workflow"], engine=POLICY["engine"],
                plan=dict(tasks=tasks, members=members))


class Planner(unittest.TestCase):
    def invoke(self, data, valid=True):
        if not isinstance(data, bytes):
            data = json.dumps(data).encode()
        with tempfile.TemporaryDirectory() as home:
            p = subprocess.run([sys.executable, "-I", "-B", PLANNER], cwd=home, env={},
                               input=data, capture_output=True, timeout=10)
            self.assertFalse(list(Path(home).iterdir()))
        if valid:
            self.assertEqual(p.returncode, 0, p.stderr)
            self.assertEqual(p.stderr, b"")
            return json.loads(p.stdout)
        self.assertNotEqual(p.returncode, 0)
        self.assertEqual(p.stdout, b"")
        self.assertNotIn(b"secret", p.stderr)
        self.assertNotIn(b"Traceback", p.stderr)

    def test_longest_path_is_neither_fifo_nor_lifo(self):
        tasks = [task("first"), task("critical"), task("child", ["critical"]), task("last")]
        data = reply(tasks, roles=["developer reviewer", "developer", "developer"])
        expected = dict(op="assign", task="critical", memberId=member(1))
        self.assertEqual(self.invoke(data), expected)
        tasks.reverse()
        data["plan"]["members"].reverse()
        data["engine"] = dict(data["engine"], strategy="lifo")
        self.assertEqual(self.invoke(data), expected)
        # A paused host policy does not dictate this author's dispatch order.
        data["engine"]["strategy"] = "priority:review,rework,unblocks"
        self.assertEqual(self.invoke(data), expected)
        for strategy in ("priority:", "priority:chain,chain", "priority:chain,unknown",
                         "priority:review,rework,unblocks,chain"):
            data["engine"]["strategy"] = strategy
            self.invoke(data, valid=False)

    def test_longest_path_beats_many_short_branches_and_checks_each_parent(self):
        leaves = [task(f"leaf{i}", ["wide"]) for i in range(4)]
        tasks = [task("wide"), *leaves, task("deep"), task("mid", ["deep"]),
                 task("join", ["deep", "mid"])]
        self.assertEqual(self.invoke(reply(tasks))["task"], "deep")
        tasks[-1]["status"] = "ready"
        self.invoke(reply(tasks), valid=False)

    def test_review_excludes_both_rounds_authors_and_busy_workers(self):
        review = task("docs", stage=2, attempt=3, round=2, note="Changed",
                      role="reviewer", implementers=[member(0), member(1)])
        assigned = task("other", status="assigned", memberId=member(2), attempt=1)
        data = reply([review, assigned], ["developer reviewer"] * 4)
        self.assertEqual(self.invoke(data), dict(op="assign", task="docs", memberId=member(3)))
        data["plan"]["members"].pop()
        self.assertIsNone(self.invoke(data))
        assigned.update(status="working", implementers=[member(2)])
        self.assertIsNone(self.invoke(data))
        assigned.update(status="review", note="Reported")
        self.assertEqual(self.invoke(data)["memberId"], member(2))

    def test_no_assignment_for_terminal_or_vacant_work(self):
        self.assertIsNone(self.invoke(reply([])))
        self.assertIsNone(self.invoke(reply([task("cold", status="cancelled"),
                                            task("later", ["cold"])])))
        self.assertIsNone(self.invoke(reply([task("gap", status="vacant")], ["reviewer"])))

    def test_refuse_inconsistent_graphs_roles_and_pins(self):
        for invalid in [
            reply([task("x"), task("x")]),
            reply([task("x", ["missing"])]),
            reply([task("y"), task("a", ["b"]), task("b", ["a"])]),
            reply([task("x", role="reviewer")]),
            reply([task("x", status="assigned", attempt=1, memberId=member(4))]),
            reply([task("x")], ["developer lead"]),
            reply([task("x", status="assigned", attempt=1, memberId=member(0)),
                   task("y", status="assigned", attempt=1, memberId=member(0))]),
            reply([task("x", status="ready", stage=2, role="reviewer", attempt=1)]),
            reply([task(f"x{n}") for n in range(33)]),
            *[dict(reply([task("x")]), **{field: value}) for field, value in (
                ("action", "engine"), ("revision", True), ("epoch", None),
                ("role", "member"), ("protected", False), ("scheduled", True),
                ("token", "secret"), ("credential", {"token": "secret"}),
            )],
        ]:
            self.invoke(invalid, valid=False)

    def test_reject_duplicate_trailing_invalid_and_oversize_input(self):
        valid = json.dumps(reply([task("x")])).encode()
        for bad in (b'{"id":"secret",' + valid[1:], valid + b"\n{}", b"\xff", valid + b" " * 262144):
            self.invoke(bad, valid=False)


if __name__ == "__main__":
    unittest.main()
