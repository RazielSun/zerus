"""Prepare one extension proposal in a clean, trusted catalog checkout. No network or publication."""

import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

# Installed as tools/submit.py, maintained in scripts/extensions/submit.py.
HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent if HERE.name == "tools" else HERE.parent.parent
sys.path.insert(0, str(TOOLS / "catalog"))
import listing
import official
import publishers
import release
import review


def clean(repo):
    """Use read-only Git operations. Refuse even unrelated local changes."""
    def git(*args):
        return review.git(repo, "--no-optional-locks", "-c", "core.fsmonitor=false", *args).strip()
    root = os.fsdecode(git("rev-parse", "--show-toplevel"))
    if Path(root).resolve() != repo or git("status", "--porcelain=v1", "--untracked-files=normal", "-z"):
        raise ValueError("use a clean checkout root and keep both input files outside it")
    return git("rev-parse", "--verify", "HEAD")


def identity(proposal):
    keys = {"apiVersion", "kind", "namespace", "manifestPath", "manifest", "review", "previous"}
    if (not isinstance(proposal, dict) or set(proposal) != keys or type(proposal["apiVersion"]) is not int
            or proposal["apiVersion"] != 1 or proposal["kind"] != "zerus-extension-proposal"
            or not isinstance(proposal["manifest"], dict)):
        raise ValueError("expected an extension proposal from hgs extension submit")
    package = proposal["manifest"]
    key, version = package.get("id"), package.get("version")
    if (not isinstance(key, str) or len(key) > 96 or "." not in key
            or any(not re.fullmatch(review.NAME, part) or part.endswith("-") for part in key.split("."))
            or not isinstance(version, str)):
        raise ValueError("invalid package identity")
    release.version(version)
    namespace, _, suffix = key.partition(".")
    filename = f"{suffix}-{version}.json"
    if (proposal["namespace"] != namespace or
            proposal["manifestPath"] != f"catalog/{namespace}/manifests/{filename}"):
        raise ValueError("proposal namespace or manifest path differs from the package")
    return key, namespace, filename, f"{suffix}.json"


def check_actor(registry, namespace, actor, actor_id):
    owner = registry.get(namespace)
    if not owner or owner.status != "active":
        raise ValueError("register an active publisher before preparing a release")
    # This is a local consistency check. The trusted PR reviewer independently
    # authenticates the real submitter and their numeric account identity.
    if actor is not None or actor_id is not None:
        if (not actor or not actor_id or not owner.can_publish(actor)
                or owner.accounts.get(actor.lower()) != actor_id):
            raise ValueError("actor and account ID must match an active publisher grant")
    return owner.owner


def next_release(latest):
    if latest is None:
        return "1.0.0"
    major, minor, patch = release.version(latest["catalogVersion"])
    if patch == 2**32 - 1:
        raise ValueError("catalog patch exhausted, prepare a reviewed release manually")
    return f"{major}.{minor}.{patch + 1}"


def prepare(folder, proposal, raw_listing):
    key, namespace, filename, card = identity(proposal)
    manifest = proposal["manifest"]
    version = manifest["version"]
    latest = review.inspect_namespace(folder) if folder.exists() else None
    number = next_release(latest)
    current = latest["packages"] if latest else []
    retired = latest["withdrawn"] if latest else []
    previous = next((row for row in current if row["id"] == key), None)
    expected = None
    if previous:
        expected = {field: previous[field] for field in ("version", "digest")}
        if release.version(version) <= release.version(previous["version"]):
            raise ValueError("increase the package version for an update")
    if proposal["previous"] != expected:
        raise ValueError("review the update against the exact currently offered version and digest")
    listing.validate(json.loads(raw_listing.decode(), object_pairs_hook=review.unique), key, version)
    offers = [path.name for path in release.sources(folder, current)]
    withdrawals = [path.name for path in release.sources(folder, retired)]
    source = folder / "manifests" / filename
    target = folder / "listings" / card
    old_card = official.read(target, 16 << 10) if previous else None
    source.parent.mkdir(parents=True, exist_ok=True)
    target.parent.mkdir(exist_ok=True)
    with source.open("xb") as out:
        out.write(official.encoded(manifest))
    args = [source]
    if previous:
        old = release.sources(folder, [previous])[0]
        args.insert(0, old)
        offers[offers.index(old.name)] = filename
    else:
        offers.append(filename)
    computed = json.loads(release.native("review", *args), object_pairs_hook=review.unique)
    # Ignore JSON formatting only. Python's normal dict equality equates
    # booleans and integers and would accept altered grant metadata.
    def canonical(value):
        return json.dumps(value, sort_keys=True, allow_nan=False)
    if (canonical(computed) != canonical(proposal["review"])
            or computed["preview"]["compatible"] is not True):
        raise ValueError("proposal review differs from the trusted CLI, regenerate the proposal")
    target.write_bytes(raw_listing)
    created = release.create(folder, number, offers, withdrawals)
    verified = review.inspect_namespace(folder)
    digest = computed["preview"]["digest"]
    if not any(row["id"] == key and row["digest"] == digest for row in verified["packages"]):
        raise ValueError("reproduced release differs from the submitted package")
    files = [source, created / f"{namespace}.json", created / "review.json", target]
    return files, old_card, {"release": number, "digest": digest,
                             "listingPath": f"catalog/{namespace}/listings/{card}"}


def replace_listing(dest, staged, old_card):
    # A check followed by replace() would silently clobber an editor's
    # intervening save. Move the original aside and claim the name without
    # overwriting anything. A second writer always gets to keep their file.
    if official.read(dest, 16 << 10) != old_card:
        raise ValueError("listing changed during preparation")
    saved = Path(tempfile.mkdtemp(dir=dest.parent, prefix=".restore-listing-")) / dest.name
    try:
        dest.rename(saved)
        try:
            if official.read(saved, 16 << 10) != old_card:
                raise ValueError("listing changed during preparation")
            os.link(staged, dest)
        except BaseException:
            try:
                os.link(saved, dest, follow_symlinks=False)
            except OSError as error:
                raise ValueError(f"concurrent edit, original preserved in listings/{saved.parent.name}") from error
            saved.unlink()
            raise
        saved.unlink()
    finally:
        remove_empty(saved.parent)


def remove_empty(path):
    try:
        path.rmdir()
    except OSError:
        pass


def materialize(root, folder, files, old_card):
    """Only add files with exclusive links. Update the reviewed listing last."""
    # Complete the slow validation outside the checkout. Stage four small
    # files on the destination filesystem for the final local operation.
    def undo(path, staged, content):
        if (path.is_file() and not path.is_symlink() and path.samefile(staged)
                and official.read(path) == content):
            path.unlink()

    with tempfile.TemporaryDirectory(dir=root, prefix=".zerus-submit-") as tmp, ExitStack() as undo_stack:
        for i, source in enumerate(files):
            relative = source.relative_to(folder.parent)
            parent = root
            for name in relative.parts[:-1]:
                parent = parent / name
                if parent.is_symlink():
                    raise ValueError("linked destination directory")
                if not parent.exists():
                    parent.mkdir()
                    undo_stack.callback(remove_empty, parent)
            dest = parent / source.name
            staged = Path(tmp) / str(i)
            content = official.read(source)
            staged.write_bytes(content)
            if source == files[-1] and old_card is not None:
                replace_listing(dest, staged, old_card)
            else:
                os.link(staged, dest)
                undo_stack.callback(undo, dest, staged, content)
        undo_stack.pop_all()


def run(repo, args):
    head = clean(repo)
    root = repo / "catalog"
    proposal = official.document(args.proposal)
    _, namespace, _, _ = identity(proposal)
    registered = publishers.load(review.registry_at(repo, head))
    owner = check_actor(registered, namespace, args.actor, args.actor_id)
    raw_listing = official.read(args.listing, 16 << 10)
    with tempfile.TemporaryDirectory(prefix="zerus-extension-submit-") as tmp:
        folder = Path(tmp).resolve() / namespace
        # Reconstruct only tracked, nonexecutable files from the inspected
        # commit. Ignored local files and Git filters never become offers.
        prefix = f"catalog/{namespace}/"
        for path, oid in review.entries(repo, head, prefix).items():
            dest = folder / path.removeprefix(prefix)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(review.blob(repo, oid))
        files, old_card, report = prepare(folder, proposal, raw_listing)
        if clean(repo) != head or official.registry(root) != registered:
            raise ValueError("checkout changed during preparation")
        materialize(root, folder, files, old_card)
    return {"apiVersion": 1, "status": "prepared", "namespace": namespace, "owner": owner,
            "manifestPath": proposal["manifestPath"], **report}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("proposal", type=Path)
    parser.add_argument("listing", type=Path)
    parser.add_argument("--hgs", type=Path, help="trusted absolute hgs executable, default PATH")
    parser.add_argument("--actor", help="check the expected GitHub submitter and account ID")
    parser.add_argument("--actor-id", type=int)
    args = parser.parse_args(argv)
    previous = release.HGS
    try:
        hgs = args.hgs or Path(shutil.which("hgs") or "")
        if not hgs.is_absolute() or not hgs.is_file() or not os.access(hgs, os.X_OK):
            raise ValueError("choose a trusted absolute hgs executable")
        release.HGS = hgs
        result = run(Path.cwd(), args)
        print(json.dumps(result, sort_keys=True))
        return 0
    except (OSError, ValueError, RecursionError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        detail = str(exc)[:320] if isinstance(exc, ValueError) else "check files, versions and checkout"
        print(json.dumps({"apiVersion": 1, "status": "blocked", "reason": detail}), file=sys.stderr)
        return 1
    finally:
        release.HGS = previous


if __name__ == "__main__":
    raise SystemExit(main())
