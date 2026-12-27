"""Reproduce the desktop mirror of an exact trusted zerus-extensions revision."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# These validators always come from this script's trusted checkout. Neither
# the source revision nor a proposed app tree contributes executable code.
APP = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(APP / "catalog"))
import official
import release
import review


LOCK = "catalog/" + official.LOCK
REVISION = "catalog/official-revision.lock"
SNAPSHOT = "client/src/extensions/official.json"


def git(repo, *args):
    return review.git(repo, "--no-optional-locks", "-c", "core.fsmonitor=false", *args).strip()


def check_source(repo, revision):
    if (not re.fullmatch(review.SHA, revision)
            or Path(os.fsdecode(git(repo, "rev-parse", "--show-toplevel"))).resolve() != repo
            or git(repo, "rev-parse", "--verify", "HEAD").decode() != revision
            or git(repo, "status", "--porcelain=v1", "--untracked-files=normal", "-z")):
        raise ValueError("use a clean upstream checkout at the exact 40-character revision")


def snapshot(repo, revision):
    # Only the single generated catalog can exceed the 256 KiB data file limit.
    row = review.git(repo, "ls-tree", "-lz", revision, "--", "catalog.json")
    match = re.fullmatch(rb"100644 blob ([0-9a-f]{40}) +([0-9]{1,10})\tcatalog\.json\0", row)
    if not match or not 0 < int(match[2]) <= official.MAX_BYTES:
        raise ValueError("expected an ordinary upstream catalog.json of at most 1 MiB")
    return review.git(repo, "cat-file", "blob", match[1].decode(), limit=official.MAX_BYTES)


def names(root):
    sources = official.document(root / LOCK)["sources"]
    if not isinstance(sources, list) or not 1 <= len(sources) <= official.MAX_SOURCES:
        raise ValueError("invalid operator selection")
    result = set()
    for row in sources:
        name = row["namespace"]
        if not isinstance(name, str) or not re.fullmatch(review.NAME, name) or name in result:
            raise ValueError("invalid selected namespace")
        result.add(name)
    if not result <= set(official.registry(root / "catalog")):
        raise ValueError("unregistered namespace")
    return result


def stage(repo, revision, dest):
    check_source(repo, revision)
    (dest / "catalog").mkdir()
    for path in (review.REGISTRY, LOCK):
        entries = review.entries(repo, revision, path)
        if set(entries) != {path}:
            raise ValueError("missing registry or operator selection")
        (dest / path).write_bytes(review.blob(repo, entries[path]))
    for namespace in sorted(names(dest)):
        for path, oid in review.entries(repo, revision, f"catalog/{namespace}/").items():
            if not path.endswith(".json"):
                raise ValueError("only namespace JSON data belongs in the mirror")
            target = dest / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(review.blob(repo, oid))
    data = snapshot(repo, revision)
    review.audit(dest / "catalog")
    if official.export(dest / "catalog") != data:
        raise ValueError("upstream catalog.json differs from its reviewed selection")
    (dest / SNAPSHOT).parent.mkdir(parents=True)
    (dest / SNAPSHOT).write_bytes(data)
    (dest / REVISION).write_bytes((revision + "\n").encode())
    return hashlib.sha256(data).hexdigest()


def inventory(root):
    paths = {LOCK, REVISION, SNAPSHOT, review.REGISTRY}
    for path in paths:
        if (root / path).resolve() != root / path:
            raise ValueError("linked mirror path")
    selected = names(root)
    for path in (root / "catalog").iterdir():
        if path.is_symlink() or (path.is_dir() and path.name not in selected | {"__pycache__"}):
            raise ValueError("unexpected namespace in the app mirror")
        if path.suffix == ".json" and path.name != "publishers.json":
            raise ValueError("unexpected top-level catalog record")
    for name in selected:
        folder = root / "catalog" / name
        if folder.is_symlink() or not folder.is_dir():
            raise ValueError("missing or linked namespace")
        for i, path in enumerate(folder.rglob("*")):
            if i >= 1024 or path.is_symlink():
                raise ValueError("oversized or linked namespace")
            if not path.is_dir():
                if not path.is_file() or path.suffix != ".json" or path.stat().st_mode & 0o111:
                    raise ValueError("only ordinary nonexecutable JSON files belong in the namespace")
                paths.add(path.relative_to(root).as_posix())
    return paths


def read(root, path):
    return official.read(root / path, official.MAX_BYTES if path == SNAPSHOT else review.LIMIT)


def preserve(repo, revision, prior, staged):
    paths = inventory(prior)
    if (prior / REVISION).exists():
        old = read(prior, REVISION)
        if (not re.fullmatch(rb"[0-9a-f]{40}\n", old)
                or git(repo, "merge-base", old.decode().strip(), revision) != old.strip()):
            raise ValueError("the upstream revision must descend from the previous accepted revision")
    previous_names = names(prior)
    if not previous_names <= names(staged):
        raise ValueError("cannot remove an accepted namespace")
    old = official.document(prior / review.REGISTRY)["events"]
    new = official.document(staged / review.REGISTRY)["events"]
    if new[:len(old)] != old:
        raise ValueError("publisher decisions are append-only")
    old = json.loads(read(prior, SNAPSHOT), object_pairs_hook=review.unique)["withdrawn"]
    new = json.loads(read(staged, SNAPSHOT), object_pairs_hook=review.unique)["withdrawn"]
    if any(row not in new for row in old):
        raise ValueError("cannot drop an accepted withdrawal")
    for path in paths:
        if "/manifests/" in path or "/releases/" in path:
            if not (staged / path).exists() or read(prior, path) != read(staged, path):
                raise ValueError("accepted manifests and releases are immutable")
    for name in previous_names:
        releases = Path("catalog") / name / "releases"
        previous = sorted(release.version(p.name) for p in (prior / releases).iterdir())
        proposed = sorted(release.version(p.name) for p in (staged / releases).iterdir())
        if proposed[:len(previous)] != previous:
            raise ValueError("release versions must advance after the accepted history")


def apply(app, staged, check):
    expected = inventory(staged)
    actual = inventory(app)
    missing = expected - actual
    removals = actual - expected
    changed = {path for path in expected & actual
               if not (app / path).exists() or read(app, path) != read(staged, path)}
    if check:
        if missing or removals or changed:
            raise ValueError("mirror differs at " + min(missing | removals | changed))
        return
    retired = json.loads(read(staged, SNAPSHOT))["withdrawn"]
    allowed = {f"catalog/{row['namespace']}/listings/{row['id'].partition('.')[2]}.json" for row in retired}
    if not removals <= allowed:
        raise ValueError("only withdrawn listings may be removed")
    scope = [LOCK, REVISION, SNAPSHOT, review.REGISTRY, *(f"catalog/{name}" for name in sorted(names(staged)))]
    if git(app, "status", "--porcelain=v1", "-z", "--", *scope):
        raise ValueError("commit or preserve pending mirror changes first")
    if any((app / path).exists() or (app / path).resolve() != app / path for path in missing):
        raise ValueError("new mirror path already exists or is linked")
    # All validation is complete. Replace individual files atomically and
    # publish the revision marker last. An interrupted update fails --check.
    for path in sorted(removals):
        (app / path).unlink()
    for path in sorted(missing | changed, key=lambda p: (p == REVISION, p)):
        dest = app / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        temp = None
        try:
            with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False) as out:
                temp = Path(out.name)
                out.write(read(staged, path))
            os.replace(temp, dest)
        finally:
            if temp is not None:
                temp.unlink(missing_ok=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", type=Path, help="trusted clean ufna/zerus-extensions checkout")
    parser.add_argument("--revision", required=True, help="exact upstream commit, full history available")
    parser.add_argument("--app", type=Path, default=APP, help="app checkout containing the mirror")
    parser.add_argument("--hgs", type=Path, help="trusted absolute hgs, otherwise use locked offline Cargo")
    parser.add_argument("--check", action="store_true", help="compare only, without modifying either checkout")
    args = parser.parse_args(argv)
    previous = release.HGS
    try:
        repo, app = args.source.resolve(), args.app.resolve()
        if repo == app:
            raise ValueError("use separate app and catalog checkouts")
        if args.hgs and (not args.hgs.is_absolute() or not args.hgs.is_file()):
            raise ValueError("choose a trusted absolute hgs executable")
        release.HGS = args.hgs or previous
        with tempfile.TemporaryDirectory(prefix="zerus-mirror-") as tmp:
            staged = Path(tmp).resolve()
            digest = stage(repo, args.revision, staged)
            preserve(repo, args.revision, APP if args.check else app, staged)
            apply(app, staged, args.check)
        print(json.dumps({"apiVersion": 1, "status": "verified" if args.check else "updated",
                          "revision": args.revision, "catalogSha256": digest}))
        return 0
    except (ValueError, KeyError, TypeError, RecursionError, RuntimeError, OSError, subprocess.SubprocessError) as error:
        print(f"catalog sync: {error}", file=sys.stderr)
        return 1
    finally:
        release.HGS = previous


if __name__ == "__main__":
    raise SystemExit(main())
