"""Review catalog data from a trusted checkout. Never execute a proposed tree."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import listing
import publishers
import release

REGISTRY = "catalog/publishers.json"
SHA = r"[a-f0-9]{40}"
NAME = r"[a-z][a-z0-9-]{0,39}"
ACCOUNT = r"[a-z0-9](?:-?[a-z0-9])*"
LIMIT = 256 * 1024


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON field")
        result[key] = value
    return result


def document(path, limit=LIMIT):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > limit:
        raise ValueError("missing, linked or oversized metadata")
    return json.loads(path.read_bytes().decode(), object_pairs_hook=unique)


def inspect_namespace(folder):
    release.check_folder(folder)
    if {p.name for p in folder.iterdir()} - {"listings", "manifests", "releases"}:
        raise ValueError("unexpected namespace content")
    history, versions = release.verify(folder)
    if not versions:
        raise ValueError("missing catalog release")
    manifests = {f"{package.partition('.')[2]}-{v}.json" for package, v in history["digests"]}
    if {p.name for p in (folder / "manifests").iterdir()} != manifests:
        raise ValueError("every source manifest must belong to a release")
    latest = document(versions[-1] / "review.json")
    cards = folder / "listings"
    if cards.is_symlink() or (cards.exists() and not cards.is_dir()):
        raise ValueError("invalid listings directory")
    expected = set()
    for package in latest["packages"]:
        name = package["id"].partition(".")[2] + ".json"
        expected.add(name)
        listing.validate(document(cards / name, 16 * 1024), package["id"], package["version"])
    if (set(p.name for p in cards.iterdir()) if cards.exists() else set()) != expected:
        raise ValueError("provide one listing for each current package")
    return latest


def audit(root):
    registry = publishers.load(document(root / "publishers.json"))
    if not (root / "kiln").is_dir():
        raise ValueError("the original Kiln release must remain present")
    releases = []
    for path in sorted(root.iterdir()):
        if path.is_symlink():
            raise ValueError("unexpected link in catalog")
        if path.is_dir() and path.name != "__pycache__":
            if path.name not in registry:
                raise ValueError("unregistered namespace")
            releases.append(inspect_namespace(path))
    return {"status": "reproduced", "releases": releases}


def git(repo, *args, limit=LIMIT):
    # The approved checkout supplies Git configuration and the contract tools.
    # No filters, attributes from a submitted checkout or executable proposal files.
    with subprocess.Popen(["git", "--no-replace-objects", *args], cwd=repo,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        out = child.stdout.read(limit + 1)
        if len(out) > limit:
            child.kill()
            raise ValueError("Git inventory or object exceeds the review limit")
        if child.wait() != 0:
            raise ValueError("missing Git objects, fetch the exact revision in a trusted checkout")
        return out


def entries(repo, commit, prefix):
    raw = git(repo, "ls-tree", "-rlz", commit, "--", prefix)
    result = {}
    total = 0
    for line in raw.split(b"\0"):
        if not line:
            continue
        meta, name = line.decode().split("\t", 1)
        mode, kind, oid, size = meta.split()
        if (mode != "100644" or kind != "blob" or not re.fullmatch(SHA, oid)
                or len(name) > 240 or not name.startswith(prefix)
                or not re.fullmatch(r"[a-z0-9./-]+", name)
                or any(not part or part.startswith(".") for part in name.split("/"))):
            raise ValueError("only ordinary nonexecutable catalog data files are accepted")
        total += int(size)
        if int(size) > LIMIT or total > 8 * 1024 * 1024 or len(result) >= 512:
            raise ValueError("catalog submission exceeds the bounded review window")
        result[name] = oid
    return result


def blob(repo, oid):
    return git(repo, "cat-file", "blob", oid)


def registry_at(repo, commit):
    files = entries(repo, commit, REGISTRY)
    if set(files) != {REGISTRY}:
        raise ValueError("expected exactly one publisher registry")
    return json.loads(blob(repo, files[REGISTRY]).decode(), object_pairs_hook=unique)


def check_changes(repo, base, head, name, changed):
    prefix = f"catalog/{name}/"
    before, after = entries(repo, base, prefix), entries(repo, head, prefix)
    if not after or not all(path in before or path in after for path in changed):
        raise ValueError("invalid namespace change")
    previous, added = set(), set()
    for path in before.keys() | after.keys():
        section, _, item = path[len(prefix):].partition("/")
        if section == "listings":
            continue
        if section not in {"manifests", "releases"}:
            raise ValueError("unexpected file in namespace")
        if path in before and before[path] != after.get(path):
            raise ValueError("published manifests and releases are immutable")
        if section == "releases":
            number = release.version(item.partition("/")[0])
            (previous if path in before else added).add(number)
    if len(added) > 1 or (added and previous and min(added) <= max(previous)):
        raise ValueError("append at most one release above the protected history")
    # Only ordinary blobs under one bounded, validated prefix reach disk.
    with tempfile.TemporaryDirectory(prefix="zerus-catalog-review-") as tmp:
        for path, oid in after.items():
            dest = Path(tmp) / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(blob(repo, oid))
        latest = inspect_namespace(Path(tmp) / prefix)
    old = {}
    if previous:
        version = ".".join(map(str, max(previous)))
        prior = json.loads(blob(repo, before[f"{prefix}releases/{version}/review.json"]))
        old = {row["id"]: row for row in prior["packages"]}
    new = {row["id"]: row for row in latest["packages"]}
    retired = {row["digest"] for row in latest["withdrawn"]}
    if any(old[key]["digest"] not in retired for key in old.keys() - new.keys()):
        raise ValueError("withdraw each removed offer explicitly")
    grants = {}
    for key, row in new.items():
        current = set(row["permissions"])
        earlier = set(old.get(key, {}).get("permissions", []))
        if current != earlier:
            grants[key] = {"added": sorted(current - earlier), "removed": sorted(earlier - current)}
    return {"release": latest, "permissionChanges": grants}


def account(login, number):
    if (not isinstance(login, str) or not re.fullmatch(ACCOUNT, login) or len(login) > 39
            or type(number) is not int or not 1 <= number <= 2**53 - 1):
        raise ValueError("invalid GitHub account")
    return login, number


def review(repo, base, head, actor, actor_id, approvals=None, resolve=None):
    """Only trusted, independently fetched approvals may enter this function."""
    if not all(re.fullmatch(SHA, commit) and git(repo, "cat-file", "-t", commit) == b"commit\n"
               for commit in (base, head)):
        raise ValueError("pin the full base and candidate commit IDs")
    if git(repo, "merge-base", base, head).decode().strip() != base:
        raise ValueError("update the proposal to include current upstream main")
    account(actor, actor_id)
    raw = git(repo, "diff-tree", "-r", "--no-renames", "--no-ext-diff",
              "--name-only", "-z", base, head)
    changes = [x.decode() for x in raw.split(b"\0") if x]
    if not changes or len(changes) > 512:
        raise ValueError("expected a bounded data-only proposal")
    registry = registry_at(repo, base)
    owners = publishers.load(registry)
    event = None
    if changes == [REGISTRY]:
        proposed = registry_at(repo, head)
        publishers.transition(registry, proposed, actor, None)
        event = proposed["events"][-1]
        name = event["namespace"]
        if actor == event["subject"] and actor_id != event["subjectId"]:
            raise ValueError("subject account does not match the submitter")
        details = {"action": event["action"], "subject": event["subject"],
                   "subjectId": event["subjectId"], "evidence": event["evidence"],
                   "requiredReviewers": event["reviewers"]}
    else:
        match = re.fullmatch(rf"catalog/({NAME})/.+", changes[0])
        if not match or any(not path.startswith(f"catalog/{match[1]}/") for path in changes):
            raise ValueError("propose one namespace, separate from enrollment or code")
        name = match[1]
        if name not in owners or not owners[name].can_publish(actor):
            raise ValueError("no active publisher grant in the protected base")
        details = check_changes(repo, base, head, name, changes)
    members = owners[name].accounts if name in owners else {}
    if actor in members and members[actor] != actor_id:
        raise ValueError("the account ID no longer matches the grant")
    result = {"apiVersion": 1, "status": "needs_review", "base": base, "head": head,
              "namespace": name, "actor": actor, "actorId": actor_id, **details}
    if approvals is None:
        return result
    conflicts = {actor_id, *members.values()}
    if event:
        conflicts.add(event["subjectId"])
        if event["action"] in {"register", "grant", "transfer"}:
            if resolve is None or resolve(event["subject"]) != event["subjectId"]:
                raise ValueError("the recipient account was not verified")
    verified = {}
    for login, number in approvals.items():
        account(login, number)
        if login not in members and login != actor and number not in conflicts:
            if number in verified.values():
                raise ValueError("review identities must be distinct")
            verified[login] = number
    if event:
        publishers.transition(registry, proposed, actor, set(verified))
    if not verified:
        raise ValueError("an independent maintainer must approve this exact revision")
    return {**result, "status": "reviewed", "approvals": verified}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--audit", action="store_true", help="reproduce all catalogs in this trusted tree")
    mode.add_argument("--head", help="local preflight only, full proposal commit ID")
    mode.add_argument("--pr", type=int, help="recheck live GitHub reviews for this open proposal")
    parser.add_argument("--actor", help="PR author handle for preflight")
    parser.add_argument("--actor-id", type=int, help="numeric GitHub account ID for preflight")
    parser.add_argument("--hgs", type=Path, help="trusted installed CLI, otherwise use offline Cargo")
    args = parser.parse_args()
    try:
        if args.hgs and (not args.hgs.is_absolute() or not args.hgs.is_file()):
            raise ValueError("choose a trusted absolute hgs path")
        release.HGS = args.hgs
        repo = release.ROOT.parent
        if (args.head is not None and not (args.head and args.actor and args.actor_id)) or (
                args.head is None and (args.actor is not None or args.actor_id is not None)):
            raise ValueError("only local preflight takes --actor and --actor-id")
        if args.audit:
            result = audit(release.ROOT)
        else:
            base = git(repo, "rev-parse", "--verify", "HEAD").decode().strip()
            if args.head:
                result = review(repo, base, args.head, args.actor.lower(), args.actor_id)
            else:
                import github_review
                result = github_review.check(repo, base, args.pr, review)
        print(json.dumps(result, sort_keys=True))
    except (ValueError, OSError, subprocess.SubprocessError, RecursionError) as error:
        print(json.dumps({"apiVersion": 1, "status": "blocked", "reason": str(error)[:512]}),
              file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
