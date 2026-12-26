"""Read-only final review in a trusted checkout. No candidate code or writes."""

import json
import re
import subprocess
from datetime import datetime

REPO = "ufna/zerus"
API = f"repos/{REPO}"


def api(endpoint, select):
    # Fixed host and fields. In particular do not pass through review bodies,
    # contributor profile fields, request headers or GitHub error responses.
    result = subprocess.run(
        ["gh", "api", "--hostname", "github.com", endpoint, "--jq", select],
        capture_output=True, timeout=30, stdin=subprocess.DEVNULL,
    )
    if result.returncode or len(result.stdout) > 256 * 1024:
        raise ValueError("could not verify GitHub evidence with the current account")
    return json.loads(result.stdout)


def pull(number, base):
    current = api(f"{API}/pulls/{number}", """{
        state, draft, base:.base.sha, head:.head.sha, target:.base.ref,
        repo:.base.repo.full_name, author:.user.login, id:.user.id, holds:
        [.labels[].name | select(.=="waiting-on-author" or .=="blocked" or
        .=="deferred" or .=="needs-decision")]}""")
    if (current["state"] != "open" or current["draft"] is not False or current["holds"]
            or current["repo"] != REPO or current["target"] != "main"):
        raise ValueError("expected an open, ready PR to upstream main without review holds")
    if current["base"] != base or api(f"{API}/commits/main", "{sha}")["sha"] != base:
        raise ValueError("use a fresh trusted checkout of upstream main")
    return current


def decisions(number, head, *, merged_at=None, submitted=None):
    # GitHub orders reviews chronologically. Preserve requests for changes
    # until dismissed or superseded. Comments never constitute a decision.
    latest = {}
    for page in range(1, 6):
        rows = api(f"{API}/pulls/{number}/reviews?per_page=100&page={page}", """[
            .[] | {id, state, commit_id, submitted_at, login:.user.login, uid:.user.id,
            explained:((.body // "") | test("[^[:space:]]"))}]""")
        for row in rows:
            if row["state"] in {"COMMENTED", "PENDING"}:
                continue
            if row["state"] not in {"APPROVED", "DISMISSED", "CHANGES_REQUESTED"}:
                raise ValueError("unknown review decision")
            if merged_at is not None and row["state"] == "APPROVED":
                # GitHub reports whole seconds. A tie cannot establish order.
                if datetime.strptime(row["submitted_at"], "%Y-%m-%dT%H:%M:%SZ") >= merged_at:
                    continue
            latest[row["uid"]] = row
        if len(rows) < 100:
            break
    else:
        raise ValueError("too many reviews to confirm the final decision")
    if any(row["state"] == "CHANGES_REQUESTED" for row in latest.values()):
        raise ValueError("resolve outstanding change requests and request re-review")
    eligible = {}
    for uid, row in latest.items():
        if row["state"] != "APPROVED" or row["commit_id"] != head or not row["explained"]:
            continue
        handle = row["login"].lower()
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,38}", handle):
            continue
        if handle in eligible or len(eligible) >= 16:
            raise ValueError("ambiguous or excessive review identities")
        eligible[handle] = (uid, row["id"])
        if submitted is not None:
            submitted[handle] = row["submitted_at"]
    return eligible


def recipient(handle):
    user = api(f"users/{handle}", "{login,id}")
    if user["login"].lower() != handle:
        raise ValueError("recipient was renamed")
    return user["id"]


def maintainers(votes):
    approvals = {}
    for handle, (uid, _) in votes.items():
        role = api(f"{API}/collaborators/{handle}/permission",
                   "{login:.user.login, id:.user.id, permission}")
        if (role["login"].lower() == handle and role["id"] == uid
                and role["permission"] in {"admin", "write", "maintain"}):
            approvals[handle] = uid
    return approvals


def check(repo, base, number, review):
    try:
        return verified(repo, base, number, review)
    except (AttributeError, TypeError, KeyError) as error:
        raise ValueError("incomplete GitHub identity or review evidence") from error


def verified(repo, base, number, review):
    if not 0 < number < 10**10:
        raise ValueError("invalid PR number")
    current = pull(number, base)
    head = current["head"]
    votes = decisions(number, head)
    approvals = maintainers(votes)
    decision = review(repo, base, head, current["author"].lower(), current["id"],
                      approvals, recipient)
    if "evidence" in decision:
        kind, ref = decision["evidence"].split(":")
        evidence = api(f"{API}/issues/{ref}", '{number, isPR:has("pull_request")}')
        if (evidence["number"] != int(ref) or evidence["isPR"] != (kind == "pr")
                or int(ref) == number):
            raise ValueError("use an existing, separate ownership or contact evidence record")
    if decision.get("action") in {"register", "grant", "transfer"}:
        if recipient(decision["subject"]) != decision["subjectId"]:
            raise ValueError("recipient changed during verification")
    if (decisions(number, head) != votes or maintainers(votes) != approvals
            or pull(number, base) != current):
        raise ValueError("the proposal or its reviews changed during verification")
    return {**decision, "pr": number,
            "reviews": {name: votes[name][1] for name in decision["approvals"]}}
