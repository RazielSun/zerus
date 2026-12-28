"""Propose one team.engine/1 assignment from a protected board's plan reply.

Feed one `hgs extension board` plan result to `python3 -I -B critical_path.py`.
The planner sees data only. Keep the token and request ID in the caller.
The caller reviews the result and pins the original revisions and epoch
when submitting it. Zerus checks availability and authorization again.

Use the longest unfinished chain first. Each task counts as one unit. Prefer
a single-role worker to leave generalists available. Break ties by stable ID.
"""

import json
import re
import sys


LIMIT = 256 * 1024
ROLES = {"developer", "reviewer"}
PRIORITIES = {"chain", "review", "rework", "unblocks"}
LABEL = re.compile(r"[a-z](?:[a-z0-9-]{0,38}[a-z0-9])?")
UUID = re.compile(r"[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}")
BUSY = {"assigned", "working"}
TERMINAL = {"accepted", "cancelled"}


def require(condition):
    if not condition:
        raise ValueError


def record(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs) and not {"token", "credential"}.intersection(obj))
    return obj


def number(n, low, high):
    require(type(n) is int and low <= n <= high)


def member_id(value):
    return UUID.fullmatch(value) and value != "00000000-0000-0000-0000-000000000000"


def policy(workflow, roles):
    require(set(workflow) == {"api", "maxRounds", "stages"})
    require(workflow["api"] == "board.workflow/1")
    number(workflow["maxRounds"], 1, 8)
    stages = workflow["stages"]
    require(isinstance(stages, list) and 2 <= len(stages) <= 12)
    require(isinstance(roles, list) and len(roles) == len(stages) and set(roles) <= ROLES)
    require(roles[0] == "developer" and roles[-1] == "reviewer")
    seen = set()
    for stage in stages:
        require(set(stage) == {"id", "onReturn"})
        require(LABEL.fullmatch(stage["id"]) and stage["id"] not in seen)
        seen.add(stage["id"])
        require(stage["onReturn"] in seen)


def views(items):
    require(isinstance(items, list) and 1 <= len(items) <= 4)
    ids, kinds = set(), set()
    for view in items:
        require(set(view) == {"id", "title", "kind"})
        require(LABEL.fullmatch(view["id"]) and view["id"] not in ids)
        require(view["kind"] in {"designer", "graph", "member", "inbox"} - kinds)
        title = view["title"]
        require(isinstance(title, str) and 1 <= len(title.encode("utf-8")) <= 40)
        require(title[0].isalnum() and title[-1].isalnum())
        require(all(c.isalnum() or c in " -" for c in title))
        require(not set(title).intersection("\u115f\u1160\u3164\uffa0"))
        ids.add(view["id"])
        kinds.add(view["kind"])


def check_text(s, limit, multiline=False):
    require(isinstance(s, str) and s == s.strip() and 1 <= len(s) <= limit)
    require(not re.search(r"[\x00-\x09\x0b-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]", s))
    require(multiline or "\n" not in s)


def eligible(task, member, roles):
    if task["role"] not in roles:
        return False
    authors = task["implementers"]
    if task["role"] == "reviewer":
        return member not in authors
    return len(authors) < 32 or member in authors


def check_task(t, tasks, people, busy):
    require(set(t) <= {"id", "title", "dependsOn", "workflow", "roles", "status", "stage",
                       "role", "round", "attempt", "memberId", "note", "implementers"})
    status = t["status"]
    require(status in BUSY | TERMINAL | {"ready", "blocked", "review", "vacant", "escalated"})
    check_text(t["title"], 160)
    deps = t["dependsOn"]
    require(isinstance(deps, list) and len(set(deps)) == len(deps) <= 8)
    require(set(deps) <= tasks.keys())
    blocked = any(tasks[d]["status"] != "accepted" for d in deps)
    require(status == "cancelled" or (status == "blocked") == blocked)

    # Upgrades may change the package policy. Each task has its own pinned roles.
    policy(t["workflow"], t["roles"])
    number(t["stage"], 1, len(t["roles"]))
    number(t["round"], 1, t["workflow"]["maxRounds"])
    number(t["attempt"], 0, 2**32 - 1)
    require(t["role"] == t["roles"][t["stage"] - 1])
    authors = t["implementers"]
    require(isinstance(authors, list) and len(set(authors)) == len(authors) <= min(32, t["attempt"]))
    require(all(member_id(m) for m in authors))
    require(authors or (t["stage"] == t["round"] == 1 and status != "escalated"))
    require(status != "accepted" or t["stage"] == len(t["roles"]))
    require(status != "escalated" or t["round"] == t["workflow"]["maxRounds"])
    require(status != "vacant" or not any(eligible(t, m, roles) for m, roles in people.items()))
    if "note" in t or status in {"accepted", "escalated", "review"}:
        check_text(t["note"], 500, multiline=True)
    assigned = status in BUSY or status == "review"
    require(assigned == ("memberId" in t))
    require(t["attempt"] >= t["stage"] + t["round"] - 2 + int(assigned or status in {"accepted", "escalated"}))
    if assigned:
        member = t["memberId"]
        require(eligible(t, member, people[member]))
        require(status == "assigned" or t["role"] != "developer" or member in authors)
        if status in BUSY:
            require(member not in busy)
            busy.add(member)


def ranks(tasks):
    """Measure distance to the farthest unfinished successor in a bounded DAG."""
    downstream = {key: [] for key in tasks}
    for key, t in tasks.items():
        for dep in t["dependsOn"]:
            downstream[dep].append(key)
    scores = {}
    while len(scores) != len(tasks):
        leaves = [k for k in tasks if k not in scores and all(c in scores for c in downstream[k])]
        require(leaves)  # No progress means a cycle, even in a disconnected component.
        for key in leaves:
            longest = max((scores[c] for c in downstream[key]), default=0)
            scores[key] = 0 if tasks[key]["status"] in TERMINAL else longest + 1
    return scores


def propose(reply):
    require(set(reply) == {"apiVersion", "kind", "api", "action", "protected", "scheduled",
                           "role", "actor", "digest", "epoch", "revision", "packageRevision",
                           "id", "engine", "workflow", "plan"})
    number(reply["apiVersion"], 1, 1)
    require(reply["kind"] == "zerus-board" and reply["api"] == "board.tasks/1")
    require(reply["action"] == "plan" and reply["protected"] is True and reply["scheduled"] is False)
    require((reply["role"] == "lead" and member_id(reply["actor"])) or
            (reply["role"] == "owner" and reply["actor"] == "owner"))
    for field in ("digest", "epoch"):
        require(re.fullmatch("[0-9a-f]{64}", reply[field]))
    for field in ("revision", "packageRevision"):
        number(reply[field], 1, 2**53 - 1)
    name = reply["id"]
    require(isinstance(name, str) and len(name) <= 96 and "." in name)
    require(all(LABEL.fullmatch(k) for k in name.split(".")))
    engine = reply["engine"]
    require(set(engine) == {"api", "roles", "strategy", "views"})
    require(engine["api"] == "team.engine/1")
    strategy = engine["strategy"]
    if strategy not in ("fifo", "lifo"):
        require(isinstance(strategy, str) and strategy.startswith("priority:"))
        keys = strategy.split(":", 1)[1].split(",")
        require(1 <= len(keys) <= 3 and len(keys) == len(set(keys)) and set(keys) <= PRIORITIES)
    policy(reply["workflow"], engine["roles"])
    views(engine["views"])
    plan = reply["plan"]
    require(set(plan) == {"members", "tasks"})
    for field in ("members", "tasks"):
        require(isinstance(plan[field], list) and len(plan[field]) <= 32)
    people, tasks, busy = {}, {}, set()
    for person in plan["members"]:
        require(set(person) == {"memberId", "roles"})
        key, roles = person["memberId"], person["roles"]
        require(member_id(key) and key not in people and key != reply["actor"])
        require(isinstance(roles, list) and 0 < len(set(roles)) == len(roles) and set(roles) <= ROLES)
        people[key] = roles
    for task in plan["tasks"]:
        key = task["id"]
        require(re.fullmatch("[a-z0-9][a-z0-9_-]{0,63}", key) and key not in tasks)
        tasks[key] = task
    for task in tasks.values():
        check_task(task, tasks, people, busy)

    score = ranks(tasks)
    workers = sorted(people.keys() - busy, key=lambda m: (len(people[m]), m))
    for key in sorted(tasks, key=lambda k: (-score[k], k)):
        task = tasks[key]
        if task["status"] != "ready" or task["attempt"] == 2**32 - 1:
            continue
        for member in workers:
            if eligible(task, member, people[member]):
                return {"op": "assign", "task": key, "memberId": member}
    return None


if __name__ == "__main__":
    try:
        raw = sys.stdin.buffer.read(LIMIT + 1)
        require(len(raw) <= LIMIT)
        reply = json.loads(raw.decode("utf-8"), object_pairs_hook=record)
        proposal = propose(reply)
    except (ValueError, KeyError, TypeError, RecursionError):
        sys.exit("Expected one protected team.engine/1 plan with scheduling paused.")
    print(json.dumps(proposal, separators=(",", ":")))
